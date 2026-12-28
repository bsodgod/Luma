//! Wisp, the small comet that is Luma's face: how it looks in each state at each moment. Its shapes and its movement come from
//! the design's `wisp.mjs`, on a square of 560. Nothing here knows a window, so the sign in the taskbar is made of it too.

use std::f32::consts::PI;

pub const SIDE: f32 = 560.;
pub const BODY: u32 = 0xbdcbf9;
pub const EYES: u32 = 0x24263d;

pub type Spot = (f32, f32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum State {
    #[default]
    Ready,
    Thinking,
    Completed,
    Coding,
    Idle,
    Listening,
    Agents,
}

impl State {
    #[cfg(test)]
    pub const ALL: [Self; 7] = [Self::Ready, Self::Thinking, Self::Completed, Self::Coding, Self::Idle, Self::Listening, Self::Agents];

    /// How long its movement takes, in seconds, until it starts over.
    pub fn long(self) -> f32 {
        match self {
            Self::Ready => 4.4,
            Self::Thinking => 2.8,
            Self::Completed | Self::Listening => 3.2,
            Self::Coding => 2.4,
            Self::Idle => 4.8,
            Self::Agents => 4.,
        }
    }

    /// The moment that shows best what it is, for those who want nothing to move.
    pub fn still(self) -> f32 {
        match self {
            Self::Completed => 0.35,
            Self::Thinking => 0.31,
            Self::Idle => 0.4,
            _ => 0.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(Spot),
    Curve(Spot, Spot, Spot),
    Close,
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub steps: Vec<Step>,
    /// How wide its line is, or nothing for one that is filled.
    pub line: Option<f32>,
    pub color: u32,
    pub solid: f32,
}

/// Where a part is, how it is turned, and how large: x' = ax + cy + e, y' = bx + dy + f.
#[derive(Clone, Copy)]
struct Place([f32; 6]);

impl Place {
    fn then(self, inner: [f32; 6]) -> Self {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, inner);
        Self([a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f])
    }
    fn to(self, x: f32, y: f32) -> Self {
        self.then([1., 0., 0., 1., x, y])
    }
    fn turn(self, degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        self.then([c, s, -s, c, 0., 0.])
    }
    fn size(self, x: f32, y: f32) -> Self {
        self.then([x, 0., 0., y, 0., 0.])
    }
    fn spot(self, (x, y): Spot) -> Spot {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
    fn grows(self) -> f32 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }
}

/// A path in the letters of SVG, all of them capitals, and the numbers that belong to them.
fn path(letters: &str, numbers: &[f32], place: Place) -> Vec<Step> {
    let (mut left, mut at) = (numbers.chunks_exact(2).map(|p| (p[0], p[1])), (0., 0.));
    let mut next = || left.next().unwrap_or_default();
    let mix = |a: Spot, b: Spot, part: f32| (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part);
    let mut steps = vec![];
    for letter in letters.chars() {
        let (a, b, to) = match letter {
            'M' => {
                at = next();
                steps.push(Step::Move(place.spot(at)));
                continue;
            }
            'Z' => {
                steps.push(Step::Close);
                continue;
            }
            'L' => { let to = next(); (mix(at, to, 1. / 3.), mix(at, to, 2. / 3.), to) }
            'Q' => { let (c, to) = (next(), next()); (mix(at, c, 2. / 3.), mix(to, c, 2. / 3.), to) }
            _ => (next(), next(), next()),
        };
        steps.push(Step::Curve(place.spot(a), place.spot(b), place.spot(to)));
        at = to;
    }
    steps
}

fn wave(t: f32, cycles: f32, offset: f32) -> f32 {
    (2. * PI * (cycles * t + offset)).sin()
}
fn beat(t: f32, center: f32, width: f32) -> f32 {
    (-(((t - center + 1.5) % 1. - 0.5) / width).powi(2)).exp()
}
fn ease(x: f32) -> f32 {
    (1. - (x.clamp(0., 1.) * PI).cos()) / 2.
}
fn gate(t: f32, start: f32, stop: f32, ramp: f32) -> f32 {
    ease((t - start) / ramp) * ease((stop - t) / ramp)
}
fn blink(t: f32, at: &[f32]) -> f32 {
    at.iter().fold(1., |open, a| open.min(1. - 0.955 * beat(t, *a, 0.019)))
}

#[derive(Default)]
struct Drawing(Vec<Piece>);

impl Drawing {
    fn fill(&mut self, letters: &str, numbers: &[f32], color: u32, place: Place) {
        self.0.push(Piece { steps: path(letters, numbers, place), line: None, color, solid: 1. });
    }

    fn line(&mut self, letters: &str, numbers: &[f32], wide: f32, solid: f32, place: Place) {
        self.0.push(Piece { steps: path(letters, numbers, place), line: Some(wide * place.grows()), color: EYES, solid });
    }

    fn oval(&mut self, rx: f32, ry: f32, color: u32, place: Place) {
        let (x, y) = (rx * 0.5523, ry * 0.5523);
        self.fill("MCCCCZ", &[rx, 0., rx, y, x, ry, 0., ry, -x, ry, -rx, y, -rx, 0., -rx, -y, -x, -ry, 0., -ry, x, -ry, rx, -y, rx, 0.], color, place);
    }

    /// Upright, and round at its top and its foot.
    fn pill(&mut self, r: f32, high: f32, color: u32, place: Place) {
        let (k, y) = (r * 0.5523, high / 2. - r);
        self.fill("MLCCLCCZ", &[r, -y, r, y, r, y + k, k, y + r, 0., y + r, -k, y + r, -r, y + k, -r, y, -r, -y, -r, -y - k, -k, -y - r, 0., -y - r, k, -y - r, r, -y - k, r, -y], color, place);
    }

    fn glint(&mut self, color: u32, place: Place) {
        self.fill("MCCCCZ", &[0., -52., 6., -25., 21., -7., 51., 0., 21., 8., 7., 21., 0., 52., -8., 23., -20., 8., -51., 0., -23., -7., -7., -24., 0., -52.], color, place);
    }

    fn face(&mut self, open: f32, place: Place) {
        self.oval(28., 37.5, EYES, place.to(5., -38.).turn(8.).size(1., open));
        self.oval(22., 35.5, EYES, place.to(79., -64.).turn(-16.).size(1., open));
    }

    /// The two points of the tail move one after the other, while the brow stays quiet.
    fn body(&mut self, t: f32, speed: f32, much: f32, shift: f32, place: Place) {
        let [a, b, c] = [0., 0.19, 0.32].map(|late| much * wave(t, speed, shift - late));
        self.fill("MCCCQCCQCZ", &[
            16., -140., 94., -140., 140., -89., 140., -17., 140., 72., 66., 141., -36., 141.,
            -92., 141., -152., 108. + 15. * b, -301. + 4. * a, 139. + 22. * a,
            -324. + 4. * a, 143. + 22. * a, -307. + 4. * a, 131. + 22. * a,
            -241., 89. + 18. * a, -187., 65. + 10. * b, -155., 11. + 8. * b,
            -198., 8. + 8. * b, -252., -3. + 13. * c, -278., -19. + 17. * c,
            -287., -25. + 17. * c, -274., -27. + 17. * c,
            -147., -36. + 11. * b, -91., -140., 16., -140.,
        ], BODY, place);
    }
}

/// Everything there is to draw, from the back to the front. `t` goes from 0 to 1.
pub fn wisp(state: State, t: f32) -> Vec<Piece> {
    let (mut d, all) = (Drawing::default(), Place([1., 0., 0., 1., 0., 0.]));
    let w = |cycles: f32| wave(t, cycles, 0.);
    match state {
        State::Ready => {
            let look = gate(t, 0.23, 0.6, 0.07);
            let place = all.to(361. + 9. * w(1.), 280. - 13. * w(2.) + 2. * w(4.)).turn(-3.3 * wave(t, 2., -0.15));
            d.body(t, 2., 0.94, 0., place);
            d.face(blink(t, &[0.254, 0.612, 0.7]), place.to(-12. * look, 14. * look - 3. * w(2.)));
        }
        State::Thinking => {
            let ping = beat(t, 0.31, 0.085) + 0.63 * beat(t, 0.72, 0.076);
            let place = all.to(359. + 6. * w(1.), 284. - 10. * w(1.) - 16. * ping).turn(1. - 7. * ping + 2. * w(1.));
            d.body(t, 2., 0.83, 0., place);
            let (eyes, size) = (place.to(2. * w(1.), -4. * ping), 0.72 + 0.32 * ping + 0.043 * w(2.));
            d.glint(EYES, eyes.to(0., -42.).turn(90. * ease((t - 0.16) / 0.28) + 90. * ease((t - 0.60) / 0.23)).size(size, size));
            d.oval(22., 35., EYES, eyes.to(80., -63.).turn(-17.).size(1., blink(t, &[0.865])));
        }
        State::Coding => {
            let press: f32 = [0.095, 0.188, 0.29, 0.402, 0.593, 0.704].iter().map(|at| beat(t, *at, 0.026)).sum();
            let place = all.to(360. + 6. * w(1.) + 4. * press, 279. - 8. * w(2.) + 5. * press).turn(-1. + 1.7 * w(2.) + 1.35 * press);
            d.body(t, 3., 0.7, 0., place);
            let screen = place.to(41., -35. + 4. * press).turn(-6.);
            d.line("MLL", &[-63., -40., -20., 0., -63., 40.], 23., 1., screen);
            d.line("ML", &[1., 26., 54., 26.], 25., 1. - 0.95 * (gate(t, 0.31, 0.445, 0.026) + gate(t, 0.73, 0.935, 0.03)), screen);
        }
        State::Completed => {
            // Two hops. It is pressed flat about its foot when it lands.
            let jump = |a: f32, b: f32| { let u = (t - a) / (b - a); if u > 0. && u < 1. { 4. * u * (1. - u) } else { 0. } };
            let (j, k) = (jump(0.16, 0.535), jump(0.578, 0.77));
            let flat = 0.155 * beat(t, 0.128, 0.043) + 0.18 * beat(t, 0.552, 0.026) + 0.075 * beat(t, 0.78, 0.025) - 0.08 * beat(t, 0.197, 0.036) - 0.035 * beat(t, 0.61, 0.03);
            let place = all.to(376. + 12. * j + 4. * k + 96. * flat, 306. - 103. * j - 35. * k + 132. * flat - 3. * w(1.)).turn(-7. * j - 2. * k + 2. * w(1.)).size(0.905 * (1. + 0.52 * flat), 0.905 * (1. - flat));
            let (a, b) = (w(2.), wave(t, 2., -0.19));
            d.fill("MCCCCQCCCQCCZ", &[
                29., -139., 91., -139., 135., -92., 135., -34., 135., 44., 60., 106., -30., 106.,
                -92., 106., -139., 77. + 20. * b, -231., 139. + 24. * a,
                -286., 174. + 24. * a, -343., 169. + 24. * a, -363., 126. + 23. * a,
                -368., 116. + 23. * a, -357., 123. + 23. * a,
                -274., 174. + 18. * a, -220., 67. + 12. * b, -113., 46. + 5. * b,
                -173., 58. + 12. * b, -220., 10. + 18. * a, -279., 54. + 18. * a,
                -288., 62. + 18. * a, -282., 48. + 18. * a,
                -245., -53. + 14. * b, -152., 46. + 10. * b, -105., -49.,
                -76., -108., -26., -139., 29., -139.,
            ], BODY, place);
            d.line("MCMC", &[-46., -39., -46., -70., -5., -75., 10., -42., 39., -44., 40., -78., 83., -79., 96., -47.], 16., 1., place.turn(-17.));
            for (x, y, wait, much) in [(165., 163., 0.15, 0.43), (226., 117., 0.219, 0.25)] {
                let p = ((t - wait) / 0.33_f32).clamp(0., 1.);
                let size = much * (PI * p).sin().max(0.).powf(1.8);
                if size > 0.01 {
                    d.glint(BODY, all.to(x + 12. * p, y - 42. * ease(p)).size(size, size));
                }
            }
        }
        State::Idle => {
            // The comet of the other states, gone limp: it lies low, its tail hangs, and it breathes.
            let breath = -wave(t, 2., -0.12);
            let place = all.to(361., 306. - 4. * breath).turn(-1.).size(1.05 - 0.012 * breath, 0.92 + 0.03 * breath);
            let [a, b, c] = [4., 16., 40.].map(|hangs| hangs + 5. * wave(t, 2., -0.3));
            d.fill("MCCCQCCQCZ", &[
                16., -140., 94., -140., 140., -89., 140., -17., 140., 72., 66., 141., -36., 141.,
                -92., 141., -152., 108. + 0.6 * b, -301., 139. + a,
                -324., 143. + a, -307., 131. + a,
                -241., 89. + 0.8 * a, -187., 65. + 0.5 * b, -155., 11. + b,
                -198., 8. + b, -252., -3. + 0.8 * c, -278., -19. + c,
                -287., -25. + c, -274., -27. + c,
                -147., -36. + 0.5 * b, -91., -140., 16., -140.,
            ], BODY, place);
            d.line("MQMQ", &[-25., -25., 4., -1., 31., -30., 57., -43., 81., -19., 103., -48.], 16., 1., place);
            for (from, much) in [(0.23, 0.88), (0.73, 1.)] {
                let p = (t + from) % 1.;
                let size = much * (0.45 + 0.6 * p) * gate(p, 0., 1., 0.17);
                if size > 0.01 {
                    d.oval(19., 19., BODY, all.to(430. + 66. * p + 9. * wave(p, 1., 0.), 134. - 92. * p).size(size, size));
                }
            }
        }
        State::Listening => {
            let (p, second) = (0.5 - 0.5 * wave(t, 6., 0.25), 0.5 - 0.5 * wave(t, 3., 0.25));
            let place = all.to(357. + 6. * w(3.), 299. + 10. * p - 5. * second).turn(2. * w(3.) + 2.7 * p);
            d.body(t, 3., 0.84, 0., place);
            d.face(blink(t, &[0.38, 0.84]), place.to(3. * w(3.), 4. * p));
            let phones = place.to(0., 3. * p);
            d.fill("MCCZ", &[-167., -80., -139., -226., 66., -241., 123., -113., 40., -207., -78., -178., -126., -72.], BODY, phones);
            let ear = phones.to(-124., -1.).turn(-23.).size(1. + 0.055 * p, 1. + 0.055 * p);
            d.pill(53., 160., EYES, ear);
            d.pill(37., 126., BODY, ear);
        }
        State::Agents => {
            let look = gate(t, 0.255, 0.49, 0.065);
            let place = all.to(370. + 20. * w(1.), 299. - 23. * w(2.)).turn(-2. + 5. * wave(t, 2., -0.35)).size(0.74, 0.74);
            d.body(t, 3., 0.9, 0., place);
            d.face(blink(t, &[0.31, 0.81]), place.to(-23. * look, -9. * look));
            let size = 0.336 + 0.025 * w(1.);
            let little = all.to(169. + 39. * wave(t, 1., -0.08), 188. - 31. * wave(t, 2., -0.16) - 30. * gate(t, 0.22, 0.49, 0.085)).turn(-3. + 9. * wave(t, 2., -0.45)).size(size, size);
            d.body(t, 4., 1.26, 0.45, little);
            d.face(blink(t, &[0.435, 0.895]), little.to(1., 13.));
        }
    }
    d.0
}

/// The outline of a filled piece, as straight lines.
pub fn outline(piece: &Piece) -> Vec<Spot> {
    const PARTS: usize = 12;
    let (mut all, mut at) = (vec![], (0., 0.));
    for step in &piece.steps {
        match *step {
            Step::Move(to) => { all.push(to); at = to }
            Step::Curve(a, b, to) => {
                all.extend((1..=PARTS).map(|i| {
                    let (t, u) = (i as f32 / PARTS as f32, 1. - i as f32 / PARTS as f32);
                    let mix = |p: f32, a: f32, b: f32, q: f32| u * u * u * p + 3. * u * u * t * a + 3. * u * t * t * b + t * t * t * q;
                    (mix(at.0, a.0, b.0, to.0), mix(at.1, a.1, b.1, to.1))
                }));
                at = to;
            }
            Step::Close => {}
        }
    }
    all
}

/// Whether a point is in it.
pub fn inside(outline: &[Spot], (x, y): Spot) -> bool {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).filter(|(a, b)| (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0).count() % 2 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_on_its_square_and_comes_back_to_where_it_began() {
        for state in State::ALL {
            for frame in 0..60 {
                for piece in wisp(state, frame as f32 / 60.) {
                    assert!(outline(&piece).iter().all(|p| (-6.0..=SIDE + 6.).contains(&p.0) && (-6.0..=SIDE + 6.).contains(&p.1)), "{state:?} {frame} {:?}", piece.color);
                }
            }
            let near = |a: Spot, b: Spot| (a.0 - b.0).abs() < 1. && (a.1 - b.1).abs() < 1.;
            let (first, last) = (wisp(state, 0.), wisp(state, 0.99999));
            assert!(outline(&first[0]).iter().zip(outline(&last[0])).all(|(a, b)| near(*a, b)), "{state:?}");
        }
    }

    #[test]
    fn it_is_the_wisp_of_the_design() {
        // The first numbers of `ready.svg` and of the still mark.
        let ready = wisp(State::Ready, 0.);
        assert_eq!(ready.iter().map(|p| p.color).collect::<Vec<_>>(), [BODY, EYES, EYES]);
        let turn = Place([1., 0., 0., 1., 361., 280.]).turn(2.67);
        let Step::Move(start) = ready[0].steps[0] else { panic!() };
        let same = turn.spot((16., -140.));
        assert!((start.0 - same.0).abs() < 0.1 && (start.1 - same.1).abs() < 0.1, "{start:?} {same:?}");
        let body = outline(&ready[0]);
        assert!(inside(&body, (361., 280.)) && !inside(&body, (60., 60.)) && !inside(&body, (110., 330.)));
    }
}
