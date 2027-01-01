//! What is at work as a network in space: what runs, what it uses, and how it hangs together. The Swarm shows its agents
//! in it, and Artex those of a security test.

use crate::graph::{Spot, far, ink};
use crate::look::*;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::Cell;
use std::collections::HashSet;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::time::{Duration, Instant};

type V3 = [f32; 3];

const FOCAL: f32 = 560.;
/// The size of the picture that the numbers were made for.
const USUAL: (f32, f32) = (1000., 700.);
const NEAR: f32 = 12.;
const FLOOR: f32 = -105.;
const LIMIT: f32 = 0.3;

const RUN: u32 = 0x3ec68a;
const WARN: u32 = 0xf0b24e;
const ERR: u32 = 0xee6666;
const GREY: u32 = 0x848e9e;
const MUTED: u32 = 0x949eb0;
const NEUTRAL: u32 = 0x8894a6;
const OWN: u32 = 0xccd3df;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Core,
    Vault,
    Mcp,
    Swarm,
    Run,
    Provider,
    Chat,
    /// Something that an agent found. It hangs near that one.
    Found,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    /// It works, or went well.
    Good,
    Own,
    Wait,
    Bad,
    Off,
    Plain,
}

impl Tone {
    fn color(self) -> u32 {
        match self {
            Tone::Good => RUN,
            Tone::Own => OWN,
            Tone::Wait => WARN,
            Tone::Bad => ERR,
            Tone::Off => GREY,
            Tone::Plain => MUTED,
        }
    }
}

/// One thing in the network.
#[derive(Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
    pub label: String,
    pub sub: String,
    pub tone: Tone,
    /// It is at work, so its link carries sparks.
    pub live: bool,
    /// What it hangs on, such as the swarm of a run. Without that, or if it is not there, it is the middle.
    pub on: Option<(Kind, String)>,
    /// What it does right now.
    pub act: Option<String>,
    /// The model that does it, or its provider.
    pub by: String,
}

impl Item {
    /// Trouble has its own color. Otherwise it is that of who made the model.
    fn color(&self) -> u32 {
        if self.by.is_empty() || matches!(self.tone, Tone::Bad | Tone::Wait | Tone::Off) { self.tone.color() } else { maker(&self.by) }
    }
}

pub enum Asked {
    Pick(Option<(Kind, String)>),
    Open(Kind, String),
}

#[derive(Clone, Copy, PartialEq)]
struct Camera {
    yaw: f32,
    pitch: f32,
    dist: f32,
    at: V3,
}

const HOME: Camera = Camera { yaw: -0.58, pitch: 0.42, dist: 610., at: [0., -16., 0.] };

struct View {
    eye: V3,
    f: V3,
    r: V3,
    u: V3,
    focal: f32,
}

/// A point on the canvas, from its middle, with how large things are there and how far away.
#[derive(Clone, Copy)]
struct Seen {
    at: Spot,
    scale: f32,
    z: f32,
}

struct Placed {
    pos: V3,
    size: f32,
    seed: f32,
    seen: Option<Seen>,
    parent: Option<usize>,
}

struct Press {
    at: Point<Pixels>,
    from: Point<Pixels>,
    moved: bool,
    pan: bool,
}

pub struct Net {
    /// All that was given, also what does not fit.
    given: Vec<Item>,
    /// What a click does, for the line under the picture.
    help: &'static str,
    /// How small it is drawn at the least, in a place smaller than the usual.
    least: f32,
    items: Vec<Item>,
    placed: Vec<Placed>,
    names: Vec<(usize, [f32; 4])>,
    camera: Camera,
    aim: Camera,
    orbit: bool,
    time: f32,
    last: Instant,
    area: Rc<Cell<Bounds<Pixels>>>,
    hover: Option<usize>,
    picked: Option<(Kind, String)>,
    press: Option<Press>,
    first: Option<(Kind, String)>,
    beat: Option<Task<()>>,
}

impl EventEmitter<Asked> for Net {}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-6);
    [a[0] / l, a[1] / l, a[2] / l]
}

impl Camera {
    fn view(&self, area: Size<Pixels>, least: f32) -> View {
        let ((sy, cy), (sp, cp)) = (self.yaw.sin_cos(), self.pitch.sin_cos());
        let eye = [self.at[0] + self.dist * cp * sy, self.at[1] + self.dist * sp, self.at[2] + self.dist * cp * cy];
        let f = unit(sub(self.at, eye));
        let r = unit([-f[2], 0., f[0]]);
        // The original has one size of picture. A larger one shows the same, but larger.
        let focal = FOCAL * (f32::from(area.width) / USUAL.0).min(f32::from(area.height) / USUAL.1).max(least);
        View { eye, f, r, u: cross(r, f), focal }
    }
}

impl View {
    fn see(&self, p: V3) -> Option<Seen> {
        let d = sub(p, self.eye);
        let z = dot(d, self.f);
        let scale = self.focal / z;
        (z >= NEAR).then(|| Seen { at: (dot(d, self.r) * scale, -dot(d, self.u) * scale - 12.), scale, z })
    }
}

/// The corners of a solid, and which of them make a face.
fn solid(kind: Kind) -> (Vec<V3>, Vec<Vec<usize>>) {
    let around = |n: usize, r: f32, y: f32| (0..n).map(move |i| { let (s, c) = (TAU * i as f32 / n as f32).sin_cos(); [r * c, y, r * s] });
    match kind {
        // The logo, as a thing.
        Kind::Core => {
            let end = |z: f32| [[0., 1.05, z], [-1., -0.68, z], [1., -0.68, z]];
            (end(-0.62).into_iter().chain(end(0.62)).collect(), vec![vec![0, 1, 2], vec![3, 4, 5], vec![0, 1, 4, 3], vec![1, 2, 5, 4], vec![2, 0, 3, 5]])
        }
        Kind::Vault => {
            let corners = (0..8).map(|i| [if i & 1 == 0 { -1. } else { 1. }, if i & 2 == 0 { -1. } else { 1. }, if i & 4 == 0 { -1. } else { 1. }]).collect();
            (corners, [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]].map(|f| f.to_vec()).to_vec())
        }
        Kind::Mcp | Kind::Chat => {
            let sides = (0..6).map(|i| vec![i, (i + 1) % 6, (i + 1) % 6 + 6, i + 6]);
            (around(6, 1., -0.44).chain(around(6, 1., 0.44)).collect(), sides.chain([(0..6).collect(), (6..12).collect()]).collect())
        }
        Kind::Swarm | Kind::Found => (around(4, 1., 0.).chain([[0., 1.15, 0.], [0., -1.15, 0.]]).collect(), (0..4).flat_map(|i| [vec![i, (i + 1) % 4, 4], vec![i, (i + 1) % 4, 5]]).collect()),
        Kind::Run | Kind::Provider => (around(6, 0.9, 0.).chain([[0., 1.32, 0.], [0., -1.32, 0.]]).collect(), (0..6).flat_map(|i| [vec![i, (i + 1) % 6, 6], vec![i, (i + 1) % 6, 7]]).collect()),
    }
}

/// How a solid is drawn.
struct Skin {
    color: u32,
    spin: f32,
    tilt: f32,
    fill: f32,
    edge: f32,
    line: f32,
}

enum Op {
    Lines(Vec<(Spot, Spot)>, Hsla, f32),
    Face(Vec<Spot>, Hsla),
    Dot(Spot, f32, Hsla),
    Card([f32; 4], f32, Hsla, Hsla),
    Text(Spot, ShapedLine),
}

fn paint(ops: Vec<Op>, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let mid = bounds.center();
    let on = |s: Spot| point(mid.x + px(s.0), mid.y + px(s.1));
    for op in ops {
        match op {
            Op::Lines(lines, color, width) => {
                let mut path = PathBuilder::stroke(px(width));
                for (a, b) in lines {
                    path.move_to(on(a));
                    path.line_to(on(b));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
            Op::Face(corners, color) => {
                let mut path = PathBuilder::fill();
                path.add_polygon(&corners.into_iter().map(on).collect::<Vec<_>>(), true);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
            Op::Dot(at, r, color) => window.paint_quad(fill(Bounds::centered_at(on(at), size(px(r * 2.), px(r * 2.))), color).corner_radii(px(r))),
            Op::Card([x, y, w, h], r, back, edge) => window.paint_quad(quad(Bounds::new(on((x, y)), size(px(w), px(h))), px(r), back, px(1.), edge, BorderStyle::Solid)),
            Op::Text(at, line) => {
                let _ = line.paint(on(at), px(14.), TextAlign::Left, None, window, cx);
            }
        }
    }
}

/// The first letters of a text, with a mark where it goes on.
pub fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most { text.into() } else { text.chars().take(most - 1).chain(['…']).collect() }
}

impl Net {
    pub fn new(help: &'static str, least: f32, _: &mut Context<Self>) -> Self {
        Self { given: vec![], help, least, items: vec![], placed: vec![], names: vec![], camera: HOME, aim: HOME, orbit: true, time: 0., last: Instant::now(), area: Rc::default(), hover: None, picked: None, press: None, first: None, beat: None }
    }

    /// Takes over what there is now, just before it is drawn. Things past what fits are left out.
    pub fn set(&mut self, items: Vec<Item>) {
        if items == self.given {
            return;
        }
        self.given = items.clone();
        let most = |kind: Kind| match kind {
            Kind::Core | Kind::Vault => 1,
            Kind::Mcp | Kind::Chat | Kind::Found => 8,
            Kind::Swarm | Kind::Provider => 6,
            Kind::Run => 18,
        };
        let hover = self.hover.and_then(|i| self.items.get(i)).map(|i| (i.kind, i.id.clone()));
        let mut counts = std::collections::HashMap::new();
        self.items = items.into_iter().filter(|i| { let n = counts.entry(i.kind).or_insert(0); *n += 1; *n <= most(i.kind) }).collect();
        self.placed.clear();
        self.names.clear();
        self.hover = hover.and_then(|h| self.find(&h));
    }

    fn find(&self, what: &(Kind, String)) -> Option<usize> {
        self.items.iter().position(|i| i.kind == what.0 && i.id == what.1)
    }

    /// What the pointer is on.
    pub fn under(&self) -> Option<(Kind, String)> {
        self.hover.map(|i| (self.items[i].kind, self.items[i].id.clone()))
    }

    pub fn orbits(&self) -> bool {
        self.orbit
    }

    pub fn toggle_orbit(&mut self, cx: &mut Context<Self>) {
        self.orbit = !self.orbit;
        cx.notify();
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        // The short way round, not all the turns the orbit has made.
        self.camera.yaw = HOME.yaw + (self.camera.yaw - HOME.yaw + PI).rem_euclid(TAU) - PI;
        (self.aim, self.orbit, self.picked) = (HOME, true, None);
        // Also when no node is picked: the page may show a chat that was picked outside the picture.
        cx.emit(Asked::Pick(None));
        cx.notify();
    }

    pub fn from_top(&mut self, cx: &mut Context<Self>) {
        self.camera.yaw = (self.camera.yaw + PI).rem_euclid(TAU) - PI;
        (self.aim, self.orbit) = (Camera { yaw: 0., pitch: 1.32, dist: 720., at: HOME.at }, false);
        cx.notify();
    }

    fn zoom(&mut self, by: f32, cx: &mut Context<Self>) {
        self.aim.dist = (self.aim.dist / by).clamp(240., 1150.);
        cx.notify();
    }

    /// Shows what was picked elsewhere on the page, and goes there.
    pub fn show(&mut self, what: Option<(Kind, String)>, cx: &mut Context<Self>) {
        self.picked = what;
        if let Some(i) = self.picked.clone().and_then(|p| self.find(&p)) {
            self.focus(i);
        }
        cx.notify();
    }

    fn focus(&mut self, i: usize) {
        let Some(p) = self.placed.get(i) else { return };
        self.aim.at = [p.pos[0].clamp(-420., 420.), (p.pos[1] - 6.).clamp(-120., 140.), p.pos[2].clamp(-420., 420.)];
        self.aim.dist = if self.items[i].kind == Kind::Core { 610. } else { self.aim.dist.min(430.).clamp(240., 480.) };
        self.orbit = false;
    }

    /// Where everything stands at this moment.
    fn place(&mut self) {
        let t = self.time;
        let count = |kind: Kind| self.items.iter().filter(|i| i.kind == kind).count() as f32;
        let (mcps, swarms, runs, providers, chats) = (count(Kind::Mcp), count(Kind::Swarm), count(Kind::Run), count(Kind::Provider), count(Kind::Chat));
        let on = |angle: f32, radius: f32, y: f32| [radius * angle.cos(), y, radius * angle.sin()];
        let mut nth = std::collections::HashMap::new();
        let view = self.camera.view(self.area.get().size, self.least);
        let core = self.items.iter().position(|i| i.kind == Kind::Core);
        let mut placed: Vec<Placed> = vec![];
        for item in &self.items {
            let n = nth.entry(item.kind).or_insert(0usize);
            *n += 1;
            // Counted from 1, as in the original.
            let (n, i) = (*n, *n as f32);
            let parent = item.on.as_ref().and_then(|on| self.find(on)).or(core).filter(|_| item.kind != Kind::Core);
            let (pos, size, name) = match item.kind {
                Kind::Core => ([0., 20. + 4. * (1.5 * t).sin(), 0.], 24., String::new()),
                Kind::Vault => ([-273., -30. + 4. * (1.1 * t + 1.2).sin(), 169.], 17., String::new()),
                Kind::Mcp => (on(-0.82 + (i - 1.) * 1.7 / mcps, 325., -36. + 3.5 * (1.25 * t + 0.9 * i).sin()), 14., format!("mcp:{}", item.id)),
                Kind::Swarm => (on(TAU / swarms * (i - 1.) + 0.35, 135., 48. + 4. * (1.4 * t + i).sin()), 16., format!("sw:{}", item.id)),
                Kind::Run => {
                    let y = if item.live { 68. + 7. * (2.4 * t + 0.8 * i).sin() } else { 12. + 28. * ((n % 3) as f32 - 1.) + 3.5 * (t + 0.8 * i).sin() };
                    (on(TAU / runs * (i - 1.) + 0.25, 225. + 34. * (n % 2) as f32, y), if item.live { 16. } else { 13. }, format!("run:{}", item.id))
                }
                Kind::Provider => (on(0.55 + (i - 1.) * TAU / providers.max(2.), 207., 18. + 5. * (1.1 * t + 1.4 * i).sin()), 12., format!("prov:{n}")),
                Kind::Found => {
                    let by = parent.and_then(|p| placed.get(p)).map_or([0.; 3], |p| p.pos);
                    // Farther out than the one who found it, and next to what that one found before.
                    let angle = by[2].atan2(by[0]) + [0.3, -0.3, 0.62, -0.62][(n - 1) % 4];
                    (on(angle, by[0].hypot(by[2]) + 62., by[1] - 46. + 3.5 * (1.3 * t + i).sin()), 12., format!("found:{}", item.id))
                }
                Kind::Chat => (on(0.14 + (i - 1.) * TAU / (chats + 1.).max(4.) * 0.78, 195., 84. + 5. * (1.65 * t + i).sin()), 16., format!("chat:{}", item.id)),
            };
            let seed = match item.kind {
                Kind::Core => 0.1,
                Kind::Vault => 0.35,
                _ => (name.bytes().fold(5381u64, |h, b| (h * 33 + b as u64) % 1_000_003) % 10_000) as f32 / 10_000.,
            };
            placed.push(Placed { pos, size, seed, seen: view.see(pos), parent });
        }
        self.placed = placed;
    }

    /// Moves everything on to now. Says whether more than the slow turning is under way.
    fn step(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;
        self.time += dt;
        if self.orbit && self.press.is_none() {
            self.aim.yaw += 0.14 * dt;
        }
        let part = 1. - 0.86f32.powf(60. * dt);
        let (c, a) = (&mut self.camera, self.aim);
        let left = (c.pitch - a.pitch).abs() * 300. + (c.yaw - a.yaw).abs() * 30. + (c.dist - a.dist).abs() + (0..3).map(|i| (c.at[i] - a.at[i]).abs()).sum::<f32>();
        c.yaw += (a.yaw - c.yaw) * part;
        c.pitch += (a.pitch - c.pitch) * part;
        c.dist += (a.dist - c.dist) * part;
        (0..3).for_each(|i| c.at[i] += (a.at[i] - c.at[i]) * part);
        self.place();
        left > 2. || self.press.is_some()
    }

    fn solid(&self, ops: &mut Vec<Op>, view: &View, kind: Kind, at: V3, size: V3, skin: Skin, alpha: f32) {
        let (corners, faces) = solid(kind);
        let ((ss, cs), (st, ct)) = (skin.spin.sin_cos(), skin.tilt.sin_cos());
        let turned: Vec<V3> = corners
            .iter()
            .map(|c| {
                let [x, y, z] = [c[0] * size[0], c[1] * size[1], c[2] * size[2]];
                let (x1, z1) = (x * cs + z * ss, -x * ss + z * cs);
                [at[0] + x1, at[1] + y * ct - z1 * st, at[2] + y * st + z1 * ct]
            })
            .collect();
        let Some(seen) = turned.iter().map(|&p| view.see(p)).collect::<Option<Vec<_>>>() else { return };
        let middle = seen.iter().map(|s| s.z).sum::<f32>() / seen.len() as f32;
        let deep = |f: &[usize]| f.iter().map(|&i| seen[i].z).sum::<f32>() / f.len() as f32;
        let mut edges = HashSet::new();
        for f in &faces {
            for i in 0..f.len() {
                let (a, b) = (f[i], f[(i + 1) % f.len()]);
                edges.insert((a.min(b), a.max(b)));
            }
        }
        let mut edges: Vec<_> = edges.into_iter().collect();
        edges.sort();
        let (back, front): (Vec<_>, Vec<_>) = edges.into_iter().partition(|&(a, b)| (seen[a].z + seen[b].z) / 2. > middle);
        let lines = |list: Vec<(usize, usize)>| list.into_iter().map(|(a, b)| (seen[a].at, seen[b].at)).collect();
        ops.push(Op::Lines(lines(back), ink(skin.color, skin.edge * 0.36 * alpha), skin.line));
        let mut order: Vec<&Vec<usize>> = faces.iter().collect();
        order.sort_by(|a, b| deep(b).total_cmp(&deep(a)));
        let light = unit([0.42, 0.78, 0.46]);
        for f in order {
            let n = unit(cross(sub(turned[f[1]], turned[f[0]]), sub(turned[f[2]], turned[f[0]])));
            let shade = (skin.fill * (0.35 + dot(n, light).abs())).min(0.85) * alpha;
            ops.push(Op::Face(f.iter().map(|&i| seen[i].at).collect(), ink(skin.color, shade)));
        }
        ops.push(Op::Lines(lines(front), ink(skin.color, skin.edge * alpha), skin.line));
    }

    /// Part of a circle around a point, tilted, then turned.
    fn arc(&self, view: &View, at: V3, radius: f32, tilt: f32, turn: f32, from: f32, sweep: f32) -> Vec<Spot> {
        let ((st, ct), (ss, cs)) = (tilt.sin_cos(), turn.sin_cos());
        let points = (0..=20).filter_map(|i| {
            let (s, c) = (from + sweep * i as f32 / 20.).sin_cos();
            let [x, y, z] = [radius * c, -radius * s * st, radius * s * ct];
            view.see([at[0] + x * cs + z * ss, at[1] + y, at[2] - x * ss + z * cs])
        });
        points.map(|s| s.at).collect()
    }

    fn draw(&mut self, window: &mut Window) -> Vec<Op> {
        let (view, t, mut ops) = (self.camera.view(self.area.get().size, self.least), self.time, vec![]);
        let line = |a: V3, b: V3| Some((view.see(a)?.at, view.see(b)?.at));
        let joined = |points: &[Spot]| points.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>();

        let mut bands: [Vec<(Spot, Spot)>; 4] = Default::default();
        for i in -6..=6 {
            for j in -6..6 {
                let (a, b, c) = (i as f32 * 70., j as f32 * 70., (j + 1) as f32 * 70.);
                let deep = (4. * (1. - (a.hypot(b + 35.) / 580.).min(1.))) as usize;
                let cell = [line([a, FLOOR, b], [a, FLOOR, c]), line([b, FLOOR, a], [c, FLOOR, a])];
                bands[deep.min(3)].extend(cell.into_iter().flatten());
            }
        }
        for (band, alpha) in bands.into_iter().zip([0.08, 0.14, 0.22, 0.30]) {
            ops.push(Op::Lines(band, ink(NEUTRAL, alpha * 0.6), 1.));
        }
        for (radius, alpha) in [(135., 0.20), (240., 0.15), (325., 0.22)] {
            let ring: Vec<Spot> = (0..=48).filter_map(|i| { let (s, c) = (TAU * i as f32 / 48.).sin_cos(); view.see([radius * c, FLOOR, radius * s]) }).map(|s| s.at).collect();
            ops.push(Op::Lines(joined(&ring), ink(NEUTRAL, alpha), 1.));
        }

        let picked = self.picked.as_ref().and_then(|p| self.find(p));
        let focus = self.hover.or(picked);
        let near = |i: usize| focus.is_none_or(|f| i == f || self.items[i].kind == Kind::Core || self.placed[f].parent == Some(i) || self.placed[i].parent == Some(f));
        let alpha = |i: usize| if near(i) { 1. } else { LIMIT };
        let flat = 3. * self.camera.pitch.sin().abs().max(0.25);
        let mut drops = vec![];
        for p in &self.placed {
            if let (Some(foot), Some(top)) = (view.see([p.pos[0], FLOOR, p.pos[2]]), p.seen) {
                let high = flat.max(1.2);
                ops.push(Op::Card([foot.at.0 - 3.2, foot.at.1 - high, 6.4, high * 2.], high, ink(0x000000, 0.42), ink(0x000000, 0.)));
                drops.push((top.at, foot.at));
            }
        }
        ops.push(Op::Lines(drops, ink(NEUTRAL, 0.20), 1.));

        for (i, p) in self.placed.iter().enumerate() {
            let Some(from) = p.parent else { continue };
            let (item, a, b) = (&self.items[i], self.placed[from].pos, p.pos);
            let mid = [(a[0] + b[0]) / 2., a[1].max(b[1]) + 38., (a[2] + b[2]) / 2.];
            let at = |u: f32| {
                let (x, y, z) = ((1. - u) * (1. - u), 2. * u * (1. - u), u * u);
                view.see([0, 1, 2].map(|n| x * a[n] + y * mid[n] + z * b[n]))
            };
            let chosen = focus.is_some_and(|f| near(i) && near(from) && (i == f || from == f));
            let dimmed = focus.is_some() && !chosen;
            let (color, strong, wide) = if chosen && !item.live {
                (OWN, 0.90, 1.6)
            } else if item.live {
                (item.color(), if dimmed { 0.22 } else { 0.85 }, 1.6)
            } else {
                (NEUTRAL, if dimmed { 0.14 } else { 0.42 }, 1.1)
            };
            let way: Vec<Spot> = (0..=12).filter_map(|n| at(n as f32 / 12.)).map(|s| s.at).collect();
            ops.push(Op::Lines(joined(&way), ink(color, strong), wide));
            if item.live || chosen {
                let speed = if matches!(item.kind, Kind::Vault | Kind::Mcp) { 0.22 } else { 0.34 };
                let sparks = if item.live && matches!(item.kind, Kind::Run | Kind::Chat) { 3 } else { 2 };
                for n in 0..sparks {
                    let u = (t * speed + n as f32 / sparks as f32 + p.seed) % 1.;
                    for (back, r, a) in [(0.044, 1.4, 0.28), (0.022, 2.2, 0.55), (0., 3.2, 1.)] {
                        if let Some(s) = (u >= back).then(|| at(u - back)).flatten() {
                            ops.push(Op::Dot(s.at, r, ink(color, a * strong)));
                        }
                    }
                }
            }
        }

        let mut order: Vec<usize> = (0..self.placed.len()).filter(|&i| self.placed[i].seen.is_some()).collect();
        order.sort_by(|&a, &b| self.placed[b].seen.map_or(0., |s| s.z).total_cmp(&self.placed[a].seen.map_or(0., |s| s.z)));
        for &i in &order {
            let (item, p) = (&self.items[i], &self.placed[i]);
            let (s, color, a, turn) = (p.size, item.color(), alpha(i), 6. * p.seed);
            let mut put = |kind: Kind, at: V3, size: V3, (color, spin, tilt, fill, edge, line): (u32, f32, f32, f32, f32, f32)| self.solid(&mut ops, &view, kind, at, size, Skin { color, spin, tilt, fill, edge, line }, a);
            match item.kind {
                Kind::Core => put(Kind::Core, p.pos, [s * 1.35; 3], (LIGHT, 0.36 * t + 0.6, 0.12, 0.16, 0.95, 1.6)),
                Kind::Vault => (0..3).for_each(|n| put(Kind::Vault, [p.pos[0], p.pos[1] + (n as f32 - 1.) * 0.6 * s, p.pos[2]], [s, s * 0.17, s], (color, 0.26 * t + 0.22 * n as f32, 0., 0.16, 0.90, 1.25))),
                Kind::Swarm => put(Kind::Swarm, p.pos, [s; 3], (color, 0.52 * t + turn, 0.30, 0.20, 0.94, 1.4)),
                Kind::Found => put(Kind::Found, p.pos, [s; 3], (color, 0.52 * t + turn, 0.30, 0.30, 0.94, 1.4)),
                Kind::Mcp => put(Kind::Mcp, p.pos, [s; 3], (color, 0.28 * t + turn, 0.34, 0.14, 0.92, 1.35)),
                Kind::Chat => put(Kind::Chat, p.pos, [s; 3], (color, 0.42 * t + turn, 0.34, 0.24, 0.92, 1.35)),
                Kind::Run => put(Kind::Run, p.pos, [s; 3], (color, if item.live { 1.05 } else { 0.32 } * t + turn, 0.18, 0.20, 0.94, 1.3)),
                Kind::Provider => put(Kind::Provider, p.pos, [s; 3], (color, 0.32 * t + turn, 0.18, 0.08, 0.60, 1.3)),
            }
        }
        for &i in &order {
            let (item, p) = (&self.items[i], &self.placed[i]);
            let turn = 0.4 * t;
            let mut arcs = vec![];
            match item.kind {
                Kind::Chat if item.live => arcs.push((1.75 * p.size, 0.85, 1.4 * t, 3.8, 1.4, 2.4)),
                Kind::Run if item.live => arcs.extend([(1.55 * p.size + 4., 1.0, 1.55 * t, 3.7, 1.35, 2.2), (1.88 * p.size + 4., -0.75, 2.1 - 1.18 * t, 3.7, 1.35, 2.2)]),
                _ => {}
            }
            for (radius, tilt, from, sweep, wide, head) in arcs {
                let arc = self.arc(&view, p.pos, radius, tilt, turn, from, sweep);
                let color = ink(item.color(), 0.9 * alpha(i));
                if let Some(&end) = arc.last() {
                    ops.push(Op::Dot(end, head, color));
                }
                ops.push(Op::Lines(joined(&arc), color, wide));
            }
            let (color, wide) = if picked == Some(i) { (ink(LIGHT, 1.), 1.8) } else if self.hover == Some(i) { (ink(0xe8ecf4, 0.72), 1.25) } else { continue };
            for n in 0..4 {
                let arc = self.arc(&view, p.pos, 1.95 * p.size + 7., 0.22, 0., 0.45 * t + n as f32 * PI / 2., 0.92);
                ops.push(Op::Lines(joined(&arc), color, wide));
            }
        }
        self.label(&mut ops, order, picked, alpha, window);
        ops
    }

    fn label(&self, ops: &mut Vec<Op>, mut order: Vec<usize>, picked: Option<usize>, alpha: impl Fn(usize) -> f32, window: &mut Window) {
        let font = window.text_style().font();
        let shape = |text: &str, high: f32, color: Hsla, weight: FontWeight| {
            let text: SharedString = text.to_string().into();
            let run = TextRun { len: text.len(), font: Font { weight, ..font.clone() }, color, background_color: None, underline: None, strikethrough: None };
            window.text_system().shape_line(text, px(high), &[run], None)
        };
        let main = |i: usize| self.hover == Some(i) || picked == Some(i);
        let rank = |i: usize| match self.items[i].kind {
            _ if main(i) => 100,
            Kind::Core => 90,
            _ if self.items[i].live && !matches!(self.items[i].kind, Kind::Vault | Kind::Mcp) => 82,
            Kind::Chat => 76,
            Kind::Swarm | Kind::Found => 70,
            Kind::Vault => 64,
            Kind::Mcp => 54,
            Kind::Run => 44,
            Kind::Provider => 36,
        };
        // The nearer come last in `order`, and win when they matter as much.
        order.reverse();
        order.sort_by_key(|&i| 100 - rank(i));
        let mut taken: Vec<[f32; 4]> = vec![];
        for i in order {
            let (item, p) = (&self.items[i], &self.placed[i]);
            let Some(s) = p.seen else { continue };
            let (strong, dim) = (main(i) || item.kind == Kind::Core, alpha(i) < 1.);
            let name = shape(&item.label, if item.kind == Kind::Core { 12.5 } else { 11.5 }, rgb(if dim { DIM } else { TEXT }).into(), if strong { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM });
            let more = shape(&item.sub, 10.5, ink(DIM, if dim { 0.6 } else { 1. }), FontWeight::NORMAL);
            let act = item.act.as_ref().map(|a| shape(a, 10., rgb(SOFT).into(), FontWeight::MEDIUM));
            let y = s.at.1 + p.size * s.scale * if item.kind == Kind::Core { 1.5 } else { 1.25 } + 8.;
            let pill = act.as_ref().map_or(0., |a| f32::from(a.width) + 26.);
            let wide = f32::from(name.width).max(f32::from(more.width)).max(pill);
            let high = 28. + if act.is_some() { 20. } else { 0. };
            let area = [s.at.0 - wide / 2., y, wide, high];
            let clash = |b: &[f32; 4]| area[0] - 5. < b[0] + b[2] && area[0] + wide + 5. > b[0] && y - 3. < b[1] + b[3] && y + high + 3. > b[1];
            if rank(i) < 95 && taken.iter().any(clash) {
                continue;
            }
            taken.push(area);
            if main(i) {
                ops.push(Op::Card([area[0] - 5., y - 2., wide + 10., high + 4.], 6., rgb(RAIL).into(), rgb(EDGE).into()));
            }
            let middle = |line: &ShapedLine| s.at.0 - f32::from(line.width) / 2.;
            ops.push(Op::Text((middle(&name), y), name));
            ops.push(Op::Text((middle(&more), y + 13.), more));
            if let Some(act) = act {
                let x = s.at.0 - pill / 2.;
                ops.push(Op::Card([x, y + 30., pill, 18.], 9., rgb(RAISED).into(), rgb(EDGE).into()));
                ops.push(Op::Dot((x + 10., y + 39.), 2.6, ink(item.color(), 0.55 + 0.45 * (4.2 * self.time + 8. * p.seed).sin())));
                ops.push(Op::Text((x + 18., y + 32.), act));
            }
        }
    }

    fn at(&self, at: Point<Pixels>) -> Option<usize> {
        let by = at - self.area.get().center();
        let at: Spot = (by.x.into(), by.y.into());
        let near = self.placed.iter().enumerate().filter_map(|(i, p)| {
            let s = p.seen?;
            let radius = p.size * s.scale;
            let named = (s.at.0 - at.0).abs() < 40. && at.1 > s.at.1 && at.1 < s.at.1 + radius * 1.25 + 34.;
            (far(s.at, at) < (radius * 1.45).max(22.) || named).then_some((i, s.z))
        });
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    fn down(&mut self, e: &MouseDownEvent, pan: bool, cx: &mut Context<Self>) {
        if e.click_count == 2 {
            if let Some((kind, id)) = self.first.take() {
                self.press = None;
                if kind == Kind::Core { self.reset(cx) } else { cx.emit(Asked::Open(kind, id)) }
            }
            return;
        }
        self.first = self.at(e.position).map(|i| (self.items[i].kind, self.items[i].id.clone()));
        self.press = Some(Press { at: e.position, from: e.position, moved: false, pan });
        cx.notify();
    }

    fn moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(press) = self.press.as_mut().filter(|_| e.pressed_button.is_some()) else {
            self.press = None;
            let hover = self.at(e.position);
            if hover != self.hover {
                self.hover = hover;
                cx.notify();
            }
            return;
        };
        let (by, whole) = (e.position - press.at, e.position - press.from);
        if !press.moved && f32::from(whole.x).hypot(f32::from(whole.y)) <= 4. {
            return;
        }
        (press.moved, press.at) = (true, e.position);
        let (dx, dy) = (f32::from(by.x), f32::from(by.y));
        let a = &mut self.aim;
        if press.pan {
            let (m, (sy, cy)) = (a.dist / 640., a.yaw.sin_cos());
            a.at[0] = (a.at[0] - (cy * dx + sy * dy) * m).clamp(-480., 480.);
            a.at[2] = (a.at[2] + (sy * dx - cy * dy) * m).clamp(-480., 480.);
        } else {
            a.yaw -= 0.0085 * dx;
            a.pitch = (a.pitch + 0.0065 * dy).clamp(-0.15, 1.40);
        }
        self.orbit = false;
        cx.notify();
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        if self.press.take().is_some_and(|p| !p.moved && !p.pan) {
            self.picked = self.first.clone();
            if let Some(i) = self.picked.as_ref().and_then(|p| self.find(p)) {
                self.focus(i);
            }
            cx.emit(Asked::Pick(self.picked.clone()));
        }
        cx.notify();
    }
}

impl Render for Net {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.step();
        let ops = self.draw(window);
        if busy {
            window.request_animation_frame();
        } else if window.is_window_active() && self.beat.is_none() {
            self.beat = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(24)).await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.beat = None;
                    cx.notify();
                });
            }));
        }
        let area = self.area.clone();
        let area_high = area.get().size.height;
        let canvas = canvas(move |bounds, _, _| area.set(bounds), move |bounds, _, window, cx| paint(ops, bounds, window, cx));
        let tools = [("Reset", Self::reset as fn(&mut Self, &mut Context<Self>)), ("Top", Self::from_top)].map(|(name, act)| button(name, name).ghost().on_click(cx.listener(move |this, _, _, cx| act(this, cx))));
        let zooms = [("+", 1.2), ("−", 0.82)].map(|(name, by)| button(name, name).ghost().on_click(cx.listener(move |this, _, _, cx| this.zoom(by, cx))));
        let orbit = chip("Orbit", "Orbit", self.orbit).on_click(cx.listener(|this, _, _, cx| this.toggle_orbit(cx)));
        let card = || row().px(px(6.)).py(px(4.)).gap(px(4.)).rounded(px(7.)).border_1().border_color(rgb(EDGE)).bg(rgb(RAISED)).occlude();
        let help = small().px_1().min_w_0().child(format!("Drag to turn it, scroll to zoom. {}", self.help));
        // In a low picture the help would cover most of it.
        let help = (area_high > px(260.)).then(|| card().min_w_0().max_w_full().child(help));
        let hud = row()
            .absolute()
            .left(px(10.))
            .right(px(10.))
            .bottom(px(10.))
            .flex_wrap()
            .justify_between()
            .gap_2()
            .children(help)
            .child(card().children(tools).child(orbit).children(zooms));
        div()
            .id("net")
            .test_support()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(INSET))
            .map(|d| match (&self.press, self.hover) {
                (Some(_), _) => d.cursor_grabbing(),
                (_, Some(_)) => d.cursor_pointer(),
                _ => d.cursor_grab(),
            })
            .child(canvas.size_full())
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| this.down(e, e.modifiers.shift, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(|this, e: &MouseDownEvent, _, cx| this.down(e, true, cx)))
            .on_mouse_move(cx.listener(|this, e, _, cx| this.moved(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.up(cx)))
            .on_mouse_up(MouseButton::Middle, cx.listener(|this, _, _, cx| this.up(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.up(cx)))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let by = f32::from(e.delta.pixel_delta(px(20.)).y) / 60.;
                this.zoom(1.14f32.powf(by.clamp(-2., 2.)), cx);
            }))
            .child(hud)
    }
}
