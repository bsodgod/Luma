//! The Vault's link graph: its forces, its picture and the mouse.

use crate::hub;
use crate::look::*;
use crate::vault::{folder_name, top};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub type Spot = (f32, f32);

const FOLDERS: [u32; 8] = [0x76a9fa, 0x56d39a, 0xf4b25c, 0xc08afa, 0x60cee0, 0xf67e7a, 0xa8d66c, 0xf284c0];
const ROOT: u32 = 0xa4aab6;
/// The forces never rest fully below this.
const CALM: f32 = 0.035;

pub enum Asked {
    Open(String),
    /// A document that a link names, but that is not there.
    Create(String),
}

struct Node {
    id: String,
    path: String,
    title: SharedString,
    folder: String,
    exists: bool,
    degree: u32,
    radius: f32,
    at: Spot,
    speed: Spot,
    phase: Spot,
    pace: Spot,
    sway: f32,
    /// When it comes in, and from where.
    enter: f32,
    from: Spot,
    grown: f32,
    dim: f32,
    named: f32,
    free: f32,
}

#[derive(Clone, Copy, PartialEq)]
struct Camera {
    x: f32,
    y: f32,
    k: f32,
}

struct Press {
    node: Option<usize>,
    at: Point<Pixels>,
    moved: bool,
}

pub struct Graph {
    all: hub::Links,
    folders: Vec<String>,
    folder: Option<String>,
    find: Entity<InputState>,
    nodes: Vec<Node>,
    edges: Vec<(usize, usize)>,
    /// How strongly each edge is shown.
    heat: Vec<f32>,
    /// Sparks on their way: an edge, when it left, how long it takes.
    sparks: Vec<(usize, f32, f32)>,
    spark: f32,
    time: f32,
    last: Instant,
    alpha: f32,
    mix: f32,
    drift: bool,
    missing: bool,
    camera: Camera,
    aim: Camera,
    fit: bool,
    area: Rc<Cell<Bounds<Pixels>>>,
    hover: Option<usize>,
    picked: Option<usize>,
    press: Option<Press>,
    /// What the first click of a double click was on. The camera has moved by the second.
    first: Option<usize>,
    /// The document open beside the graph.
    open: Option<String>,
    beat: Option<Task<()>>,
    _typing: Subscription,
}

impl EventEmitter<Asked> for Graph {}

/// A steady stream of numbers from 0 to 1 that depends on the id only.
fn stream(id: &str) -> impl FnMut() -> f32 {
    const BIG: u64 = 2_147_483_647;
    let mut h = id.bytes().fold(2_166_136_261u64, |h, b| (h * 16_777_619 + b as u64) % BIG);
    move || {
        h = (h * 1_103_515_245 + 12_345) % BIG;
        (h % 100_000) as f32 / 100_000.
    }
}

fn spring(t: f32) -> f32 {
    let u = t.clamp(0., 1.) - 1.;
    1. + 2.25 * u * u * u + 1.25 * u * u
}

pub fn far(a: Spot, b: Spot) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

pub fn ink(color: u32, opacity: f32) -> Hsla {
    Hsla::from(rgb(color)).opacity(opacity.clamp(0., 1.))
}

struct Streak {
    from: Spot,
    to: Spot,
    width: f32,
    color: Hsla,
}

struct Disc {
    at: Spot,
    radius: f32,
    fill: Hsla,
    edge: Hsla,
    width: f32,
    dashed: bool,
}

/// One frame, measured from the middle of the canvas.
#[derive(Default)]
struct Picture {
    lines: BTreeMap<(u8, u8, bool), Vec<(Spot, Spot)>>,
    streaks: Vec<Streak>,
    discs: Vec<Disc>,
    names: Vec<(Spot, ShapedLine)>,
    tip: Option<(Bounds<Pixels>, ShapedLine)>,
}

impl Picture {
    /// A spark on the way from `a` to `b`, `u` of the way there.
    fn spark(&mut self, a: Spot, b: Spot, u: f32, long: f32, width: f32, color: u32, alpha: f32) {
        let whole = far(a, b);
        if alpha < 0.04 || whole < 14. {
            return;
        }
        let at = |d: f32| {
            let part = (whole * u + d).clamp(0., whole) / whole;
            (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)
        };
        self.streaks.push(Streak { from: at(-2.2 * long), to: at(0.75 * long), width: width + 2.8, color: ink(color, alpha * 0.26) });
        self.streaks.push(Streak { from: at(-long), to: at(0.), width, color: ink(color, alpha * 0.95) });
        let light = [16, 8, 0].iter().fold(0, |c, by| c | (((color >> by) & 0xff) + 45).min(255) << by);
        self.discs.push(Disc { at: at(0.), radius: 0.85 * width, fill: ink(light, alpha), edge: ink(light, 0.), width: 0., dashed: false });
    }

    fn paint(self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let mid = bounds.center();
        let on = |s: Spot| point(mid.x + px(s.0), mid.y + px(s.1));
        for ((alpha, width, hot), lines) in self.lines {
            let mut path = PathBuilder::stroke(px(width as f32 / 20.));
            for (a, b) in lines {
                path.move_to(on(a));
                path.line_to(on(b));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ink(if hot { 0xb0bace } else { 0x767e90 }, alpha as f32 / 40.));
            }
        }
        for s in self.streaks {
            let mut path = PathBuilder::stroke(px(s.width)).with_style(PathStyle::Stroke(StrokeOptions { line_width: s.width, line_cap: LineCap::Round, ..Default::default() }));
            path.move_to(on(s.from));
            path.line_to(on(s.to));
            if let Ok(path) = path.build() {
                window.paint_path(path, s.color);
            }
        }
        for d in self.discs {
            let r = px(d.radius);
            let style = if d.dashed { BorderStyle::Dashed } else { BorderStyle::Solid };
            window.paint_quad(quad(Bounds::centered_at(on(d.at), size(r * 2., r * 2.)), r, d.fill, px(d.width), d.edge, style));
        }
        for (at, line) in self.names {
            let _ = line.paint(on(at), px(14.), TextAlign::Left, None, window, cx);
        }
        if let Some((area, line)) = self.tip {
            let area = Bounds::new(area.origin + mid, area.size);
            window.paint_quad(quad(area, px(6.), rgb(RAISED), px(1.), rgb(EDGE), BorderStyle::Solid));
            let _ = line.paint(area.origin + point(px(10.), px(5.)), px(15.), TextAlign::Left, None, window, cx);
        }
    }
}

impl Graph {
    pub fn new(find: Entity<InputState>, cx: &mut Context<Self>) -> Self {
        let _typing = cx.subscribe(&find, |_, _, event: &InputEvent, cx| if matches!(event, InputEvent::Change) { cx.notify() });
        let still = Camera { x: 0., y: 0., k: 1. };
        Self {
            all: Default::default(),
            folders: vec![],
            folder: None,
            find,
            nodes: vec![],
            edges: vec![],
            heat: vec![],
            sparks: vec![],
            spark: 0.3,
            time: 0.,
            last: Instant::now(),
            alpha: CALM,
            mix: 0.,
            drift: true,
            missing: true,
            camera: still,
            aim: still,
            fit: false,
            area: Rc::default(),
            hover: None,
            picked: None,
            press: None,
            first: None,
            open: None,
            beat: None,
            _typing,
        }
    }

    /// Forgets another project's picture.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        (self.folder, self.picked) = (None, None);
        self.nodes.clear();
        self.load(Default::default(), cx);
    }

    pub fn load(&mut self, all: hub::Links, cx: &mut Context<Self>) {
        self.folders = all.nodes.iter().filter(|n| n.exists).map(|n| top(&n.path).to_string()).filter(|f| !f.is_empty()).collect::<BTreeSet<_>>().into_iter().collect();
        if self.folder.as_ref().is_some_and(|f| !self.folders.contains(f)) {
            self.folder = None;
        }
        let first = self.nodes.is_empty();
        self.all = all;
        self.build(first, cx);
    }

    pub fn show(&mut self, open: Option<String>, cx: &mut Context<Self>) {
        self.open = open;
        cx.notify();
    }

    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.fit = true;
        cx.notify();
    }

    pub fn drifts(&self) -> bool {
        self.drift
    }

    pub fn toggle_drift(&mut self, cx: &mut Context<Self>) {
        self.drift = !self.drift;
        cx.notify();
    }

    pub fn shows_missing(&self) -> bool {
        self.missing
    }

    pub fn toggle_missing(&mut self, cx: &mut Context<Self>) {
        self.missing = !self.missing;
        self.build(true, cx);
    }

    /// Lays out what is to be seen. What was there before keeps its place, unless it comes in anew.
    fn build(&mut self, anew: bool, cx: &mut Context<Self>) {
        let picked = self.picked.take().map(|i| self.nodes[i].id.clone());
        let old: HashMap<String, Node> = self.nodes.drain(..).map(|n| (n.id.clone(), n)).collect();
        let home: HashMap<&str, &str> = self.all.nodes.iter().map(|n| (n.id.as_str(), top(&n.path))).collect();
        let near: Option<HashSet<&str>> = self.folder.as_deref().map(|f| {
            let own = |id: &str| home.get(id) == Some(&f);
            let ties = self.all.edges.iter().filter(|e| own(&e.source) || own(&e.target)).flat_map(|e| [e.source.as_str(), e.target.as_str()]);
            ties.chain(self.all.nodes.iter().filter(|n| own(&n.id)).map(|n| n.id.as_str())).collect()
        });
        let mut shown: Vec<_> = self.all.nodes.iter().filter(|n| (n.exists || self.missing) && near.as_ref().is_none_or(|near| near.contains(n.id.as_str()))).collect();
        shown.sort_by(|a, b| a.id.cmp(&b.id));
        for (i, n) in (1u32..).zip(&shown) {
            let was = old.get(&n.id);
            let (angle, out) = ((i - 1) as f32 * 2.399_963, 24. * (i as f32).sqrt());
            let mut next = stream(&n.id);
            let turn = std::f32::consts::TAU;
            let phase = (next() * turn, next() * turn);
            let pace = (0.58 + 0.52 * next(), 0.54 + 0.52 * next());
            self.nodes.push(Node {
                id: n.id.clone(),
                path: n.path.clone(),
                title: n.title.clone().into(),
                folder: top(&n.path).into(),
                exists: n.exists,
                degree: n.degree,
                radius: 4.8 + (2.1 * (n.degree as f32).sqrt()).min(9.),
                at: was.map_or((angle.cos() * out, angle.sin() * out), |w| w.at),
                speed: (0., 0.),
                phase,
                pace,
                sway: (3.8 + 3.4 * next()) / (1. + 0.18 * n.degree as f32),
                enter: was.filter(|_| !anew).map_or(self.time, |w| w.enter),
                from: (0., 0.),
                grown: 1.,
                dim: 1.,
                named: was.filter(|_| !anew).map_or(0., |w| w.named),
                free: 1.,
            });
        }
        let place: HashMap<&str, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
        let mut seen = HashSet::new();
        self.edges = self.all.edges.iter().filter_map(|e| Some((*place.get(e.source.as_str())?, *place.get(e.target.as_str())?))).filter(|&(a, b)| a != b && seen.insert((a.min(b), a.max(b)))).collect();
        self.heat = vec![0.; self.edges.len()];
        self.picked = picked.and_then(|id| self.nodes.iter().position(|n| n.id == id));
        (self.hover, self.press, self.first) = (None, None, None);
        self.sparks.clear();
        let n = self.nodes.len();
        if n == 0 {
            return cx.notify();
        }
        // Fewer steps for a very large vault, so that it opens without a wait.
        let steps = (if n > 80 { 55 } else { 105 }).min(40_000_000 / (n * n)).max(8);
        for i in 1..=steps {
            self.push((1. - i as f32 / steps as f32).max(CALM), 0.62, 1., 28., None);
        }
        self.alpha = CALM;
        // Each comes out of the middle of its folder, one folder after the other.
        let mut middles: BTreeMap<String, (Spot, f32)> = BTreeMap::new();
        for node in &self.nodes {
            let m = middles.entry(node.folder.clone()).or_default();
            *m = ((m.0.0 + node.at.0, m.0.1 + node.at.1), m.1 + 1.);
        }
        let turns: HashMap<String, (usize, Spot)> = middles.into_iter().enumerate().map(|(i, (f, (sum, n)))| (f, (i, (sum.0 / n, sum.1 / n)))).collect();
        for (i, node) in self.nodes.iter_mut().enumerate() {
            let (turn, middle) = turns[&node.folder];
            node.from = middle;
            if anew || !old.contains_key(&node.id) {
                node.enter = self.time + (0.045 * turn as f32 + 0.012 * (i % 24) as f32).min(0.36);
            }
        }
        self.fit = self.fit || anew;
        cx.notify();
    }

    /// One step of the forces. Says how fast the fastest goes.
    fn push(&mut self, alpha: f32, damp: f32, s: f32, most: f32, held: Option<usize>) -> f32 {
        let n = self.nodes.len();
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (self.nodes[i].at, self.nodes[j].at);
                let (mut dx, mut dy) = (a.0 - b.0, a.1 - b.1);
                let mut d = dx * dx + dy * dy;
                if d > 180_000. {
                    continue;
                }
                if d < 1. {
                    let apart = |v: usize| if v % 5 == 2 { 1. } else { (v % 5) as f32 - 2. };
                    (dx, dy) = (apart(7 * i + j), apart(i + 3 * j));
                    d = dx * dx + dy * dy;
                }
                let f = 2600. * alpha / d.max(34.) * s / d.sqrt();
                let (fx, fy) = (dx * f, dy * f);
                let v = &mut self.nodes[i].speed;
                *v = (v.0 + fx, v.1 + fy);
                let v = &mut self.nodes[j].speed;
                *v = (v.0 - fx, v.1 - fy);
            }
        }
        for &(a, b) in &self.edges {
            let (p, q) = (self.nodes[a].at, self.nodes[b].at);
            let d = far(p, q);
            if d >= 1. {
                let f = (d - 84.) * 0.052 * alpha * s / d;
                let (fx, fy) = ((q.0 - p.0) * f, (q.1 - p.1) * f);
                let v = &mut self.nodes[a].speed;
                *v = (v.0 + fx, v.1 + fy);
                let v = &mut self.nodes[b].speed;
                *v = (v.0 - fx, v.1 - fy);
            }
        }
        let keep = damp.powf(s);
        let mut top = 0f32;
        for (i, n) in self.nodes.iter_mut().enumerate() {
            if held == Some(i) {
                n.speed = (0., 0.);
                continue;
            }
            let pull = 0.015 * alpha * s;
            n.speed = ((n.speed.0 - n.at.0 * pull) * keep, (n.speed.1 - n.at.1 * pull) * keep);
            let go = ((n.speed.0 * s).clamp(-most, most), (n.speed.1 * s).clamp(-most, most));
            n.at = (n.at.0 + go.0, n.at.1 + go.1);
            top = top.max(go.0.abs()).max(go.1.abs());
        }
        top
    }

    fn held(&self) -> Option<usize> {
        self.press.as_ref().and_then(|p| p.node)
    }

    /// Where a node is on the canvas, from its middle.
    fn on_screen(&self, n: &Node) -> Spot {
        let c = &self.camera;
        let s = spring((self.time - n.enter) / 0.42);
        let sway = |phase: f32, pace: f32| n.sway * n.free * self.mix * (pace * self.time + phase).sin();
        let at = |from: f32, to: f32| (from + (to - from) * s) * c.k;
        (at(n.from.0, n.at.0) + c.x + sway(n.phase.0, n.pace.0), at(n.from.1, n.at.1) + c.y + sway(n.phase.1, n.pace.1))
    }

    fn size(&self, n: &Node) -> f32 {
        n.radius * self.camera.k.sqrt().clamp(0.78, 1.55) * n.grown * spring((self.time - n.enter) / 0.42).max(0.05)
    }

    /// Moves everything on to now. Says whether more than the drift is under way.
    fn step(&mut self, find: &str) -> bool {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;
        self.time += dt;
        let (s, t) = (dt * 60., self.time);
        let part = |rate: f32| 1. - (-rate * dt).exp();
        let held = self.held().filter(|_| self.press.as_ref().is_some_and(|p| p.moved));
        let mut busy = held.is_some() || self.press.is_some();
        let area = self.area.get().size;
        if self.fit && area.width > px(0.) && !self.nodes.is_empty() {
            let first = self.camera == Camera { x: 0., y: 0., k: 1. };
            let (low, high) = self.nodes.iter().fold(((f32::MAX, f32::MAX), (f32::MIN, f32::MIN)), |(l, h), n| ((l.0.min(n.at.0), l.1.min(n.at.1)), (h.0.max(n.at.0), h.1.max(n.at.1))));
            let (w, h) = ((high.0 - low.0).max(90.), (high.1 - low.1).max(90.));
            let k = ((f32::from(area.width) - 130.) / w).min((f32::from(area.height) - 120.) / h).clamp(0.16, 1.85);
            self.aim = Camera { x: -(low.0 + high.0) / 2. * k, y: -(low.1 + high.1) / 2. * k, k };
            if first {
                self.camera = self.aim;
            }
            self.fit = false;
        }
        if self.alpha > CALM + 0.001 || busy {
            busy |= self.push(self.alpha, 0.87, s, 16., held) > 0.02;
        }
        self.alpha = CALM + (self.alpha - CALM) * if held.is_some() { 0.988f32 } else { 0.974 }.powf(s);
        self.mix += (if self.drift { 1. } else { 0. } - self.mix) * part(3.);
        busy |= !self.drift && self.mix > 0.01;

        let focus = held.or(self.hover).or(self.picked.filter(|_| find.is_empty()));
        let mut lit = HashSet::new();
        if let Some(f) = focus {
            lit.insert(f);
            lit.extend(self.edges.iter().filter_map(|&(a, b)| (a == f).then_some(b).or((b == f).then_some(a))));
        }
        let all = focus.is_none() && find.is_empty();
        for (i, n) in self.nodes.iter_mut().enumerate() {
            let on = all || lit.contains(&i) || focus.is_none() && (n.title.to_lowercase().contains(find) || n.path.to_lowercase().contains(find));
            let to = |on: bool, a: f32, b: f32| if on { a } else { b };
            let grown = if held == Some(i) { 1.38 } else if self.hover == Some(i) { 1.32 } else { to(self.picked == Some(i), 1.18, 1.) };
            let dim = to(on, 1., 0.2);
            busy |= (n.grown - grown).abs() > 0.004 || (n.dim - dim).abs() > 0.01 || t < n.enter + 0.42;
            n.grown += (grown - n.grown) * part(15.);
            n.dim += (dim - n.dim) * part(10.);
            n.free += (to(held == Some(i), 0., 1.) - n.free) * part(10.);
        }
        let open = self.open.as_ref().and_then(|o| self.nodes.iter().position(|n| n.path == *o && n.exists));
        let touch = |e: &(usize, usize), n: Option<usize>| n.is_some_and(|n| e.0 == n || e.1 == n);
        for (e, heat) in self.edges.iter().zip(&mut self.heat) {
            let to = if touch(e, held.or(self.hover)) { 1. } else if touch(e, self.picked) || touch(e, open) { 0.78 } else { 0. };
            busy |= (*heat - to).abs() > 0.01;
            *heat += (to - *heat) * part(11.);
        }
        self.sparks.retain(|(_, from, long)| t < from + long);
        if self.mix > 0.35 && t >= self.spark && self.sparks.len() < 5 && !self.edges.is_empty() {
            let i = (173. * t + 7. * self.sparks.len() as f32) as usize % self.edges.len();
            self.sparks.push((i, t, 1.9 + 0.26 * ((i + 1) % 5) as f32));
            self.spark = t + 0.42 + 0.18 * ((i + 1) % 4) as f32;
        }
        let (c, a, go) = (&mut self.camera, self.aim, 1. - 0.82f32.powf(s));
        busy |= (c.x - a.x).abs() + (c.y - a.y).abs() > 0.3 || (c.k / a.k - 1.).abs() > 0.002;
        (c.x, c.y, c.k) = (c.x + (a.x - c.x) * go, c.y + (a.y - c.y) * go, c.k + (a.k - c.k) * go);
        busy
    }

    fn draw(&mut self, window: &mut Window, dt: f32) -> Picture {
        let mut p = Picture::default();
        let t = self.time;
        let at: Vec<Spot> = self.nodes.iter().map(|n| self.on_screen(n)).collect();
        let come: Vec<f32> = self.nodes.iter().map(|n| ((t - n.enter) / 0.42).clamp(0., 1.)).collect();
        let half = { let s = self.area.get().size; (f32::from(s.width) / 2., f32::from(s.height) / 2.) };
        let seen = |s: Spot, by: f32| s.0.abs() < half.0 + by && s.1.abs() < half.1 + by;
        for (i, &(a, b)) in self.edges.iter().enumerate() {
            let (heat, fade, dim) = (self.heat[i], come[a].min(come[b]), self.nodes[a].dim.min(self.nodes[b].dim));
            let alpha = (0.30 + 0.48 * heat) * dim * fade;
            p.lines.entry(((alpha * 40.) as u8, ((1.15 + 0.65 * heat) * 20.) as u8, heat > 0.25)).or_default().push((at[a], at[b]));
            if heat > 0.04 {
                for n in 0..if far(at[a], at[b]) > 165. { 2 } else { 1 } {
                    let u = (0.5 * t + 0.37 * (i + 1) as f32 + 0.5 * n as f32) % 1.;
                    p.spark(at[a], at[b], u, 9., 2.3, 0xf5b848, 0.96 * heat * fade * (u * std::f32::consts::PI).sin().max(0.).sqrt());
                }
            }
        }
        for &(i, from, long) in &self.sparks {
            let ((a, b), u) = (self.edges[i], (t - from) / long);
            let alpha = 0.78 * (u * std::f32::consts::PI).sin() * come[a].min(come[b]) * self.nodes[a].dim.min(self.nodes[b].dim);
            p.spark(at[a], at[b], u, 7.5, 1.9, 0xd6e0f6, alpha);
        }
        let held = self.held();
        let main = |i: usize| held == Some(i) || self.hover == Some(i) || self.picked == Some(i);
        for (i, n) in self.nodes.iter().enumerate() {
            let (r, alpha) = (self.size(n), n.dim * (1.6 * come[i]).min(1.));
            if !seen(at[i], r + 20.) {
                continue;
            }
            let mut ring = |radius: f32, fill: Hsla, edge: Hsla, width: f32, dashed: bool| p.discs.push(Disc { at: at[i], radius, fill, edge, width, dashed });
            let color = self.folders.iter().position(|f| *f == n.folder).map_or(ROOT, |i| FOLDERS[i % FOLDERS.len()]);
            let none = ink(color, 0.);
            let glow = if held == Some(i) { Some((12., 0.24)) } else if main(i) { Some((9., 0.18)) } else { (n.degree >= 3).then_some((5., 0.09)) };
            if let Some((more, a)) = glow {
                ring(r + more, ink(color, alpha * a), none, 0., false);
            }
            if n.exists {
                ring(r, ink(color, alpha), ink(INSET, alpha), 1.4, false);
            } else {
                ring(r, ink(INSET, 1.), ink(0x969eae, 0.9 * alpha), 1.4, true);
            }
            if held == Some(i) {
                ring(r + 5.5, none, ink(LIGHT, alpha), 1.8, false);
            } else if self.picked == Some(i) {
                let beat = 1.4 * (2.8 * t).sin();
                ring(r + 4. + beat, none, ink(LIGHT, alpha), 1.5, false);
                ring(r + 8.8 - beat, none, ink(0xf5b848, 0.42 * alpha), 1.1, false);
            } else if n.grown > 1.02 {
                ring(r + 4., none, ink(0xf0f4fc, 0.85 * ((n.grown - 1.) / 0.32).min(1.) * alpha), 1.3, false);
            }
        }

        // Names: what matters most is placed first, and the rest only where there is room.
        let focused = self.nodes.iter().any(|n| n.dim < 0.6);
        let mut order: Vec<usize> = (0..self.nodes.len()).filter(|&i| come[i] >= 0.85 && seen(at[i], 60.)).collect();
        order.sort_by_key(|&i| (!main(i), self.nodes[i].dim < 0.6, u32::MAX - self.nodes[i].degree));
        let font = window.text_style().font();
        let mut placed: Vec<(f32, f32, f32, f32)> = vec![];
        let mut wanted = vec![false; self.nodes.len()];
        let shape = |text: SharedString, high: f32, color: Hsla, weight: FontWeight, window: &Window| {
            let run = TextRun { len: text.len(), font: Font { weight, ..font.clone() }, color, background_color: None, underline: None, strikethrough: None };
            window.text_system().shape_line(text, px(high), &[run], None)
        };
        let mut drawn: Vec<(usize, SharedString, f32, FontWeight)> = vec![];
        for i in order {
            let n = &self.nodes[i];
            let text: SharedString = if n.title.chars().count() > 28 { format!("{}…", n.title.chars().take(27).collect::<String>()).into() } else { n.title.clone() };
            let weight = if main(i) { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM };
            let wide = f32::from(shape(text.clone(), 11., ink(TEXT, 1.), weight, window).width);
            let (x, y) = (at[i].0 - wide / 2., at[i].1 + self.size(n) + 4.);
            // What has a name keeps it a little longer, so that the drift does not make names flicker.
            let (gx, gy) = if n.named > 0.5 { (1., 0.) } else { (6., 3.) };
            let free = !placed.iter().any(|q| x - gx < q.2 && x + wide + gx > q.0 && y - gy < q.3 && y + 13. + gy > q.1);
            wanted[i] = main(i) || free && !(focused && n.dim < 0.6);
            if wanted[i] {
                placed.push((x, y, x + wide, y + 13.));
            }
            drawn.push((i, text, wide, weight));
        }
        for (n, on) in self.nodes.iter_mut().zip(&wanted) {
            n.named += (if *on { 1. } else { 0. } - n.named) * (1. - (-12. * dt).exp());
        }
        for (i, text, wide, weight) in drawn {
            let n = &self.nodes[i];
            let alpha = n.named * (0.45 + 0.55 * n.dim);
            if alpha > 0.03 {
                let spot = (at[i].0 - wide / 2., at[i].1 + self.size(n) + 4.);
                let shade = shape(text.clone(), 11., ink(0x0a0b0f, 0.92 * alpha), weight, window);
                let line = shape(text, 11., ink(if main(i) { 0xf2f5fa } else { 0xaeb4c0 }, alpha), weight, window);
                p.names.push(((spot.0 + 0.8, spot.1 + 0.8), shade));
                p.names.push((spot, line));
            }
        }
        if let Some(i) = self.hover.filter(|_| held.is_none()) {
            let n = &self.nodes[i];
            let line = shape(format!("{} · {} · {}", n.title, self.home(n), links(n.degree)).into(), 11., ink(TEXT, 1.), FontWeight::MEDIUM, window);
            let wide = f32::from(line.width) + 20.;
            let x = (at[i].0 - wide / 2.).clamp(-half.0 + 6., (half.0 - wide - 6.).max(-half.0 + 6.));
            let y = (at[i].1 - self.size(n) - 36.).max(-half.1 + 6.);
            p.tip = Some((Bounds::new(point(px(x), px(y)), size(px(wide), px(25.))), line));
        }
        p
    }

    fn home(&self, n: &Node) -> String {
        if n.exists { folder_name(&n.folder) } else { "unresolved".into() }
    }

    fn find_node(&self, at: Point<Pixels>) -> Option<usize> {
        let at = self.from_middle(at);
        let near = self.nodes.iter().enumerate().filter(|(_, n)| self.time - n.enter > 0.084);
        near.map(|(i, n)| (i, far(self.on_screen(n), at), self.size(n))).filter(|(_, d, r)| *d < (r + 8.).max(16.)).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, ..)| i)
    }

    fn from_middle(&self, at: Point<Pixels>) -> Spot {
        let by = at - self.area.get().center();
        (by.x.into(), by.y.into())
    }

    fn zoom(&mut self, by: f32, about: Spot, cx: &mut Context<Self>) {
        let a = &mut self.aim;
        let k = (a.k * by).clamp(0.16, 4.2);
        let part = k / a.k;
        *a = Camera { x: about.0 - (about.0 - a.x) * part, y: about.1 - (about.1 - a.y) * part, k };
        cx.notify();
    }

    fn pick(&mut self, node: Option<usize>, cx: &mut Context<Self>) {
        self.picked = node;
        if let Some(n) = node.map(|i| &self.nodes[i]) {
            (self.aim.x, self.aim.y) = (-n.at.0 * self.aim.k, -n.at.1 * self.aim.k);
        }
        cx.notify();
    }

    fn follow(&self, node: usize, cx: &mut Context<Self>) {
        let n = &self.nodes[node];
        cx.emit(if n.exists { Asked::Open(n.path.clone()) } else { Asked::Create(n.title.to_string()) });
    }

    fn down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        if e.click_count == 2 {
            if let Some(node) = self.first.take() {
                self.press = None;
                self.follow(node, cx);
            }
            return;
        }
        let node = self.find_node(e.position);
        self.first = node;
        self.press = Some(Press { node, at: e.position, moved: false });
        if node.is_some() {
            self.alpha = self.alpha.max(0.25);
        }
        cx.notify();
    }

    fn moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let k = self.camera.k;
        let Some(press) = self.press.as_mut().filter(|_| e.pressed_button == Some(MouseButton::Left)) else {
            self.press = None;
            let hover = self.find_node(e.position);
            if hover != self.hover {
                self.hover = hover;
                cx.notify();
            }
            return;
        };
        let by = e.position - press.at;
        let by: Spot = (by.x.into(), by.y.into());
        if !press.moved && by.0.hypot(by.1) <= 3. {
            return;
        }
        (press.moved, press.at) = (true, e.position);
        match press.node {
            Some(i) => {
                let n = &mut self.nodes[i];
                n.at = (n.at.0 + by.0 / k, n.at.1 + by.1 / k);
                self.alpha = self.alpha.max(0.48);
            }
            None => {
                for c in [&mut self.camera, &mut self.aim] {
                    (c.x, c.y) = (c.x + by.0, c.y + by.1);
                }
            }
        }
        cx.notify();
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        match press.moved {
            false => self.pick(press.node, cx),
            true if press.node.is_some() => self.alpha = self.alpha.max(0.76),
            true => {}
        }
        cx.notify();
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let folders = std::iter::once(None).chain(self.folders.iter().cloned().map(Some)).enumerate().map(|(i, f)| {
            let on = self.folder == f;
            chip(("graph-folder", i), f.as_deref().map_or("All folders".into(), folder_name), on).on_click(cx.listener(move |this, _, _, cx| {
                this.folder = if on { None } else { f.clone() };
                this.build(true, cx);
            }))
        });
        let switches = [("Unresolved", self.missing, Self::toggle_missing as fn(&mut Self, &mut Context<Self>)), ("Drift", self.drift, Self::toggle_drift)];
        let switches = switches.map(|(name, on, act)| chip(name, name, on).on_click(cx.listener(move |this, _, _, cx| act(this, cx))));
        let zooms = [("Fit", 0.), ("+", 1.28), ("−", 0.78)].map(|(name, by)| button(name, name).ghost().on_click(cx.listener(move |this, _, _, cx| if by == 0. { this.fit(cx) } else { this.zoom(by, (0., 0.), cx) })));
        row()
            .flex_none()
            .flex_wrap()
            .justify_between()
            .gap_2()
            .child(chips().children(folders))
            .child(row().flex_wrap().gap(px(5.)).child(div().w(px(170.)).child(Input::new(&self.find).bg(rgb(INSET)))).children(switches).children(zooms))
    }

    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = panel().flex_none().flex_row().items_center().gap_3().px_3().py_2().min_h(px(42.));
        let Some(i) = self.picked else {
            return bar.child(small().flex_1().min_w_0().truncate().text_size(px(12.)).child("Click a node to focus · Double-click to open · Drag a node to tug physics · Drag background to pan · Scroll to zoom"));
        };
        let n = &self.nodes[i];
        let what = if n.exists { n.path.clone() } else { "unresolved wikilink".into() };
        bar.child(div().flex_1().min_w_0().truncate().child(format!("{} · {what} · {}", n.title, links(n.degree))))
            .child(button("follow", if n.exists { "Open document" } else { "Create note" }).primary().on_click(cx.listener(move |this, _, _, cx| this.follow(i, cx))))
            .child(button("deselect", "Deselect").ghost().on_click(cx.listener(|this, _, _, cx| this.pick(None, cx))))
    }
}

fn links(n: u32) -> String {
    format!("{n} link{}", if n == 1 { "" } else { "s" })
}

impl Render for Graph {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let find = self.find.read(cx).value().trim().to_lowercase();
        let before = self.time;
        let busy = self.step(&find);
        let picture = self.draw(window, self.time - before);
        if busy {
            window.request_animation_frame();
        } else if (self.drift || self.picked.is_some()) && window.is_window_active() && self.beat.is_none() && !self.nodes.is_empty() {
            // The drift is slow, so it needs no more than this.
            self.beat = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.beat = None;
                    cx.notify();
                });
            }));
        }
        let area = self.area.clone();
        let known = area.get().size.width > px(0.);
        let view = cx.weak_entity();
        let canvas = canvas(
            move |bounds, _, cx| {
                area.set(bounds);
                // Without a size there is no way to fit it in, so the first frame only measures.
                if !known {
                    let _ = view.update(cx, |_, cx| cx.notify());
                }
            },
            move |bounds, _, window, cx| if known { picture.paint(bounds, window, cx) },
        );
        let none = self.nodes.is_empty().then(|| div().absolute().inset_0().flex().items_center().justify_center().p_6().text_color(rgb(DIM)).child("No project docs yet — add notes and connect them with [[wikilinks]] to populate the graph."));
        let field = div()
            .id("graph")
            .test_support()
            .relative()
            .flex_1()
            // It takes all the room there is, but never that of the bar below.
            .min_h(px(60.))
            .overflow_hidden()
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(INSET))
            .map(|d| match (&self.press, self.hover) {
                (Some(_), _) => d.cursor_grabbing(),
                (_, Some(_)) => d.cursor_pointer(),
                _ => d.cursor_grab(),
            })
            .child(canvas.size_full())
            .children(none)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e, _, cx| this.down(e, cx)))
            .on_mouse_move(cx.listener(|this, e, _, cx| this.moved(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.up(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.up(cx)))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let by = f32::from(e.delta.pixel_delta(px(20.)).y) / 20.;
                let about = this.from_middle(e.position);
                // One notch of a wheel is three lines.
                this.zoom(1.16f32.powf((by / 3.).clamp(-2., 2.)), about, cx);
            }));
        col().size_full().gap_2().child(self.tools(cx)).child(field).child(self.bar(cx))
    }
}
