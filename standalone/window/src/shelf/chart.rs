//! Draws the tables and charts of answers. The first row of numbers has the color of the model's maker, the others are grey.

use super::show::number;
use super::{Item, Kind};
use crate::Luma;
use crate::graph::ink;
use crate::look::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;

/// How large it is drawn.
#[derive(Clone, Copy, PartialEq)]
pub enum Size {
    /// On a tile of the page, without words that nobody could read there.
    Tiny,
    Answer,
    Whole,
}

/// The point of a line that the pointer is at: which chart, and which of its rows.
pub type Over = Option<(SharedString, usize)>;

fn colors(model: &str) -> [Hsla; 3] {
    [rgb(maker(model)).into(), rgb(TEXT).into(), ink(DIM, 0.68)]
}

/// Round numbers from the lowest to the highest, for the lines of a chart.
fn ticks(low: f64, high: f64, about: f64) -> Vec<f64> {
    let span = if high > low { high - low } else if low != 0. { low.abs() } else { 1. };
    let raw = span / about;
    let ten = 10f64.powf(raw.log10().floor());
    let step = [1., 2., 2.5, 5., 10.].into_iter().map(|m| m * ten).find(|s| *s >= raw * 0.999).unwrap_or(raw);
    let (first, last) = ((low / step).floor(), ((low + span) / step).ceil());
    (0..=((last - first) as usize).min(20)).map(|i| (first + i as f64) * step).map(|v| if v.abs() < step / 1000. { 0. } else { v }).collect()
}

/// The numbers beside the lines of a chart, in one unit and as exact as the steps between them: 0, 2.5, 1,500, 1.25M.
fn marks(ticks: &[f64]) -> Vec<String> {
    let most = ticks.iter().fold(0., |most: f64, v| most.max(v.abs()));
    let (by, end) = match most {
        v if v >= 1e9 => (1e9, "B"),
        v if v >= 1e6 => (1e6, "M"),
        v if v >= 1e4 => (1e3, "K"),
        _ => (1., ""),
    };
    let step = ticks.windows(2).next().map_or(1., |t| (t[1] - t[0]) / by);
    // As many places as a step has: 25 has none, 2.5 one, and 0.25 two.
    let places = (0..9usize).find(|n| {
        let whole = step * 10f64.powi(*n as i32);
        whole > 0.99 && (whole - whole.round()).abs() < 0.01
    });
    let one = |v: &f64| match places {
        _ if *v == 0. => "0".into(),
        Some(places) => commas(&format!("{:.places$}", v / by)) + end,
        None => format!("{v:.1e}"),
    };
    ticks.iter().map(one).collect()
}

/// "1500.5" as "1,500.5".
fn commas(number: &str) -> String {
    let whole = number.find('.').unwrap_or(number.len());
    let mut out = String::new();
    for (i, c) in number.char_indices() {
        if i < whole && c.is_ascii_digit() && (whole - i) % 3 == 0 && out.ends_with(|c: char| c.is_ascii_digit()) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A cell as it stands in a chart. Programs write 33.333333333333336, which nobody can read. The table has all of it.
fn brief(cell: &str) -> String {
    match cell.parse::<f64>() {
        Ok(n) if n != 0. && cell.split_once('.').is_some_and(|(_, after)| after.len() > 4 && after.bytes().all(|b| b.is_ascii_digit())) => {
            // Four figures count, or two behind the point of a larger number.
            let places = (3. - n.abs().log10().floor()).clamp(2., 12.) as usize;
            commas(format!("{n:.places$}").trim_end_matches('0').trim_end_matches('.'))
        }
        _ => cell.into(),
    }
}

/// The sign that all numbers have, such as a percent sign: it goes to the scale too.
fn unit<'a>(mut cells: impl Iterator<Item = &'a String>) -> &'static str {
    if cells.by_ref().filter(|c| !c.is_empty()).all(|c| c.ends_with('%')) { "%" } else { "" }
}

/// The numbers of a chart, by row and then by column.
fn values(item: &Item) -> Vec<Vec<Option<f64>>> {
    item.rows.iter().map(|row| row.iter().skip(1).map(|c| number(c)).collect()).collect()
}

fn range(values: &[Vec<Option<f64>>]) -> (f64, f64) {
    values.iter().flatten().flatten().fold((f64::MAX, f64::MIN), |(low, high), v| (low.min(*v), high.max(*v)))
}

/// About how wide a word is in small letters.
fn wide(text: &str) -> f32 {
    text.chars().map(|c| if c.is_ascii() && !"mwMW%".contains(c) { 6.3 } else { 9.5 }).sum()
}

/// What the numbers are: which color is what, or only their name if there is one kind of them.
fn legend(item: &Item) -> Option<Div> {
    if let [_, name] = &item.columns[..] {
        let known = name == "%" || item.name.to_lowercase().contains(&name.to_lowercase());
        return (!known).then(|| small().truncate().child(name.clone()));
    }
    let colors = colors(&item.model);
    let one = |(i, name): (usize, &String)| row().min_w_0().gap(px(6.)).child(div().flex_none().w(px(12.)).h(px(3.)).rounded_full().bg(colors[i % 3])).child(small().text_color(rgb(SOFT)).truncate().child(name.clone()));
    (item.columns.len() > 2).then(|| row().flex_wrap().gap_x_4().gap_y_1().children(item.columns.iter().skip(1).enumerate().map(one)))
}

/// Bars that lie, so that every name can be read. The number stands at the end of its bar.
fn bars(item: &Item, size: Size, most: usize) -> Div {
    let (values, colors) = (values(item), colors(&item.model));
    let (low, high) = range(&values);
    let (low, high) = (low.min(0.), high.max(0.));
    let span = (high - low).max(f64::MIN_POSITIVE);
    let tiny = size == Size::Tiny;
    let label = item.rows.iter().flat_map(|r| &r[1..]).map(|c| wide(&brief(c))).fold(0., f32::max) + 10.;
    let names = item.rows.iter().map(|r| wide(&r[0])).fold(0., f32::max) + 4.;
    let bar = |c: usize, v: Option<f64>, said: &str| {
        let (from, to) = v.map_or((0., 0.), |v| ((v.min(0.) - low) / span, (v.max(0.) - low) / span));
        let (from, to) = (from as f32, to as f32);
        let one = div().absolute().left(relative(from)).w(relative(to - from)).when(v.is_some_and(|v| v != 0.), |d| d.min_w(px(2.))).top(px(if tiny { 0. } else { 3. })).bottom(px(if tiny { 0. } else { 3. })).rounded_r(px(3.)).bg(colors[c % 3]);
        let said = (!tiny).then(|| small().absolute().left(relative(to)).ml(px(6.)).top_0().line_height(px(16.)).text_color(rgb(SOFT)).whitespace_nowrap().child(brief(said)));
        div().relative().h(px(if tiny { 6. } else { 16. })).child(one).children(said)
    };
    let line = |(cells, values): (&Vec<String>, &Vec<Option<f64>>)| {
        let name = (!tiny).then(|| div().flex_none().w(relative(0.38)).max_w(px(names)).text_size(px(12.)).line_height(px(16.)).text_color(rgb(SOFT)).truncate().child(cells[0].clone()));
        let own = col().flex_1().min_w_0().mr(px(if tiny { 0. } else { label })).gap(px(if tiny { 2. } else { 1. })).children(values.iter().enumerate().map(|(c, v)| bar(c, *v, &cells[c + 1])));
        row().gap(px(10.)).children(name).child(own)
    };
    col().gap(px(if tiny { 5. } else if values.first().is_some_and(|v| v.len() > 1) { 8. } else { 5. })).children(item.rows.iter().zip(&values).take(most).map(line))
}

/// Where a chart of lines has its points: all from 0 to 1, up from the lowest line of the scale.
struct Course {
    lines: Vec<Vec<Option<(f32, f32)>>>,
    scale: Vec<(f32, String)>,
}

fn course(item: &Item, size: Size) -> Course {
    let values = values(item);
    let (low, high) = range(&values);
    // Near zero the scale begins there, or a small change would look like a large one.
    let low = if low > 0. && low < high * 0.5 { 0. } else { low };
    let ticks = ticks(low, high, if size == Size::Whole { 6. } else { 4. });
    let (first, last) = (ticks[0], ticks[ticks.len() - 1]);
    let up = |v: f64| ((v - first) / (last - first)) as f32;
    let along = |i: usize| i as f32 / (values.len() - 1).max(1) as f32;
    let unit = unit(item.rows.iter().flat_map(|r| &r[1..]));
    Course {
        lines: (0..item.columns.len() - 1).map(|c| values.iter().enumerate().map(|(i, row)| row[c].map(|v| (along(i), up(v)))).collect()).collect(),
        scale: ticks.iter().map(|v| up(*v)).zip(marks(&ticks).into_iter().map(|text| text + unit)).collect(),
    }
}

/// Which names stand under a chart: as many as fit, all as far from each other.
fn named(count: usize, fit: usize) -> Vec<usize> {
    let step = (count - 1).div_ceil(fit.max(2) - 1).max(1);
    (0..count).step_by(step).collect()
}

/// Draws the lines and what is at the pointer. A place without a number is a gap.
fn paint(course: &Course, colors: [Hsla; 3], over: Option<usize>, bounds: Bounds<Pixels>, tiny: bool, window: &mut Window) {
    let on = |(x, y): (f32, f32)| point(bounds.origin.x + bounds.size.width * x, bounds.origin.y + bounds.size.height * (1. - y));
    let mut dot = |at: Point<Pixels>, r: f32, color: Hsla| window.paint_quad(fill(Bounds::centered_at(at, size(px(r * 2.), px(r * 2.))), color).corner_radii(px(r)));
    let mut alone = vec![];
    let mut paths = vec![];
    for (c, line) in course.lines.iter().enumerate().rev() {
        let mut path = PathBuilder::stroke(px(if tiny { 1.5 } else { 2. }));
        for part in line.split(Option::is_none) {
            let points: Vec<_> = part.iter().flatten().map(|p| on(*p)).collect();
            match &points[..] {
                [] => {}
                [one] => alone.push((*one, colors[c % 3])),
                [first, rest @ ..] => {
                    path.move_to(*first);
                    rest.iter().for_each(|p| path.line_to(*p));
                }
            }
        }
        paths.push((path, colors[c % 3]));
    }
    alone.into_iter().for_each(|(at, color)| dot(at, 2.5, color));
    for (path, color) in paths {
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
    if let Some(i) = over {
        let mut dot = |at: Point<Pixels>, r: f32, color: Hsla| window.paint_quad(fill(Bounds::centered_at(at, size(px(r * 2.), px(r * 2.))), color).corner_radii(px(r)));
        for (c, at) in course.lines.iter().enumerate().filter_map(|(c, line)| Some((c, on((*line.get(i)?)?)))) {
            dot(at, 6., rgb(BODY).into());
            dot(at, 4., colors[c % 3]);
        }
    }
}

/// What stands beside the pointer: the name of the place, and each number there.
fn tip(item: &Item, i: usize, along: f32) -> Option<Div> {
    let (cells, colors) = (item.rows.get(i)?, colors(&item.model));
    let one = |(c, cell): (usize, &String)| {
        let name = (item.columns.len() > 2).then(|| div().flex_1().min_w_0().truncate().text_color(rgb(DIM)).child(item.columns[c + 1].clone()));
        row().gap_2().text_size(px(11.5)).child(div().flex_none().w(px(8.)).h(px(3.)).rounded_full().bg(colors[c % 3])).children(name).child(div().flex_none().font_weight(FontWeight::MEDIUM).child(if cell.is_empty() { "–".into() } else { brief(cell) }))
    };
    let card = col().absolute().top_0().w(px(150.)).px_2().py(px(6.)).gap(px(2.)).rounded(px(6.)).border_1().border_color(rgb(EDGE)).bg(rgb(RAISED)).child(small().truncate().child(cells[0].clone())).children(cells.iter().skip(1).enumerate().map(one));
    // On the side that has more room.
    Some(if along < 0.5 { card.left(relative(along)).ml(px(12.)) } else { card.right(relative(1. - along)).mr(px(12.)) })
}

impl Luma {
    /// Lines over a scale. `room` is about how wide the whole is.
    fn lines(&self, item: &Item, key: &SharedString, size: Size, room: f32, cx: &mut Context<Self>) -> Div {
        let (course, colors, tiny) = (course(item, size), colors(&item.model), size == Size::Tiny);
        let high = px(match size {
            Size::Tiny => 90.,
            Size::Answer => 180.,
            Size::Whole => (Room::now().high * 0.45).clamp(160., 380.),
        });
        let count = item.rows.len();
        let over = self.parts.shelf.over.as_ref().filter(|(at, i)| at == key && *i < count && !tiny).map(|(_, i)| *i);
        let along = |i: usize| i as f32 / (count - 1).max(1) as f32;
        let gutter = if tiny { 0. } else { course.scale.iter().map(|(_, t)| wide(t)).fold(0., f32::max) + 10. };
        let grid = (!tiny).then(|| course.scale.iter().map(|(y, _)| div().absolute().left_0().right_0().bottom(relative(*y)).h(px(1.)).bg(if size == Size::Whole { ink(EDGE, 0.6) } else { rgb(LINE).into() })).collect::<Vec<_>>());
        let scale = (!tiny).then(|| {
            let one = |(y, text): &(f32, String)| small().absolute().right(px(10.)).bottom(relative(*y)).mb(px(-8.)).h(px(16.)).child(text.clone());
            div().flex_none().relative().w(px(gutter)).h(high).children(course.scale.iter().map(one))
        });
        let area = Rc::new(Cell::new(Bounds::default()));
        let (seen, at, view) = (area.clone(), key.clone(), cx.weak_entity());
        let line = over.map(|i| div().absolute().top_0().bottom_0().left(relative(along(i))).w(px(1.)).bg(rgb(EDGE)));
        let drawn = canvas(move |bounds, _, _| area.set(bounds), move |bounds, (), window, _| paint(&course, colors, over, bounds, tiny, window)).absolute().inset_0();
        let plot = div()
            .id(SharedString::from(format!("plot-{key}")))
            .relative()
            .flex_1()
            .min_w_0()
            .h(high)
            .children(grid.into_iter().flatten())
            .children(line)
            .child(drawn)
            .children(over.and_then(|i| tip(item, i, along(i))))
            .when(!tiny, |d| {
                d.on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                    let part = (event.position.x - seen.get().origin.x) / seen.get().size.width.max(px(1.));
                    let over = Some((at.clone(), (part.clamp(0., 1.) * (count - 1) as f32).round() as usize));
                    if this.parts.shelf.over != over {
                        this.parts.shelf.over = over;
                        cx.notify();
                    }
                }))
                .on_hover(move |on, _, cx| {
                    if !on {
                        let _ = view.update(cx, |this, cx| {
                            this.parts.shelf.over = None;
                            cx.notify();
                        });
                    }
                })
            });
        let names = (!tiny).then(|| {
            let longest = item.rows.iter().map(|r| wide(&r[0])).fold(20., f32::max).min(110.);
            let one = |i: usize| {
                let name = small().absolute().top_0().w(px(longest + 8.)).truncate().child(item.rows[i][0].clone());
                match i {
                    0 => name.left_0(),
                    i if i + 1 == count => name.right_0().text_right(),
                    i => name.left(relative(along(i))).ml(px(-(longest + 8.) / 2.)).text_center(),
                }
            };
            div().relative().h(px(16.)).mt(px(6.)).ml(px(gutter)).children(named(count, ((room - gutter) / (longest + 24.)) as usize).into_iter().map(one))
        });
        col().child(row().items_start().children(scale).child(plot)).children(names)
    }

    /// A chart, whole or small. `room` is about how wide it gets.
    pub(super) fn chart(&self, item: &Item, key: &SharedString, size: Size, room: f32, cx: &mut Context<Self>) -> Div {
        let most = match size {
            Size::Tiny => 8,
            Size::Answer => 15,
            Size::Whole => usize::MAX,
        };
        let drawn = if item.kind == Kind::Bars { bars(item, size, most) } else { self.lines(item, key, size, room, cx) }.pt(px(if size == Size::Tiny { 0. } else { 8. }));
        col().gap(px(10.)).children(legend(item).filter(|_| size != Size::Tiny)).child(drawn)
    }
}

/// How wide the part of a cell is that has to stay together.
fn unbroken(text: &str) -> f32 {
    let longest = if text.chars().count() <= 12 { wide(text) } else { text.split_whitespace().map(wide).fold(0., f32::max) };
    longest * 1.12 + 4.
}

/// The columns of a table: how wide each is, and which have numbers and stand to the right.
pub fn columns(item: &Item) -> (Vec<Column>, Vec<usize>) {
    let sample = || item.rows.iter().take(200);
    let one = |c: usize| {
        let longest = sample().map(|r| wide(&r[c])).fold(wide(&item.columns[c]) + 6., f32::max);
        // Four fifths of the cells fit in a line, and one long text does not push the others away.
        let mut all: Vec<f32> = sample().map(|r| wide(&r[c])).collect();
        all.sort_by(f32::total_cmp);
        let usual = all.get(all.len() * 4 / 5).copied().unwrap_or(longest).max(wide(&item.columns[c]) + 6.).max(longest * 0.4);
        // No word is torn apart, and a short cell stays in one line. `look.rs` lets a column get 0.65 of its least.
        let least = sample().map(|r| &r[c]).chain([&item.columns[c]]).map(|text| unbroken(text)).fold(30., f32::max);
        (usual.clamp(30., 320.), least.min(150.) / 0.65)
    };
    let numbers = |c: &usize| {
        let mut cells = sample().map(|r| &r[*c]).filter(|c| !c.is_empty()).peekable();
        *c > 0 && cells.peek().is_some() && cells.all(|c| number(c).is_some())
    };
    ((0..item.columns.len()).map(one).collect(), (0..item.columns.len()).filter(numbers).collect())
}

/// The first rows of a table.
pub fn first_rows(item: &Item, key: &SharedString, most: usize) -> Div {
    let (columns, right) = columns(item);
    let one = |(i, cells): (usize, &Vec<String>)| {
        let cells = cells.iter().enumerate().map(|(c, text)| cell(columns[c]).when(right.contains(&c), |d| d.text_right()).line_clamp(3).text_ellipsis().child(text.clone()));
        line(SharedString::from(format!("{key}-{i}"))).items_start().py(px(6.)).text_size(px(12.5)).children(cells).into_any_element()
    };
    let heads: Vec<&str> = item.columns.iter().map(String::as_str).collect();
    numbers(&columns, &heads, &right, item.rows.iter().take(most).enumerate().map(one).collect(), "")
}

#[cfg(test)]
mod tests {
    use super::super::{Item, Kind};
    use super::{Size, brief, columns, course, marks, named, ticks, wide};

    fn item(kind: Kind, rows: &[&[&str]]) -> Item {
        let rows: Vec<Vec<String>> = rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect();
        Item { kind, columns: vec!["c".into(); rows[0].len()], rows, ..Default::default() }
    }

    #[test]
    fn a_scale_has_round_numbers_around_all_values() {
        assert_eq!(ticks(0., 41., 4.), [0., 20., 40., 60.]);
        assert_eq!(ticks(0., 100., 4.), [0., 25., 50., 75., 100.]);
        assert_eq!(ticks(-3., 4., 4.), [-4., -2., 0., 2., 4.]);
        assert_eq!(ticks(0.21, 0.29, 4.).len(), 6);
        assert_eq!(ticks(0.002, 0.002, 4.).last(), Some(&0.004));
        for (low, high) in [(5., 5.), (0., 0.), (-1e12, 1e12), (1e-9, 2e-9), (99.99, 100.01)] {
            let t = ticks(low, high, 4.);
            assert!(t.len() >= 2 && t.len() <= 9 && t[0] <= low + low.abs() * 1e-9 && *t.last().unwrap() >= high - high.abs() * 1e-9 && t.iter().all(|v| v.is_finite()), "{low} {high} {t:?}");
        }
    }

    #[test]
    fn numbers_beside_a_scale_are_short_and_true() {
        let table: [(&[f64], &str); 9] = [
            (&[0., 2.5, 5.], "0 2.5 5.0"),
            (&[-2000., 0., 2000.], "-2,000 0 2,000"),
            (&[0., 5000., 10_000.], "0 5K 10K"),
            (&[0., 1_250_000., 2_500_000.], "0 1.25M 2.50M"),
            (&[-3e9, 0.], "-3B 0"),
            // Lines that are close together do not get the same number.
            (&[100., 100.5, 101.], "100.0 100.5 101.0"),
            (&[98.25, 98.5, 98.75], "98.25 98.50 98.75"),
            (&[0., 0.0025, 0.005], "0 0.0025 0.0050"),
            (&[0., 2e-11, 4e-11], "0 2.0e-11 4.0e-11"),
        ];
        table.iter().for_each(|(ticks, said)| assert_eq!(marks(ticks).join(" "), *said));
    }

    #[test]
    fn a_long_number_in_a_chart_is_cut_to_what_counts() {
        for (cell, said) in [("33.333333333333336", "33.33"), ("0.30000000000000004", "0.3"), ("-1234.567891", "-1,234.57"), ("0.0000123456", "0.00001235"), ("12.5", "12.5"), ("0.00000", "0.00000"), ("1.23456 %", "1.23456 %"), ("", "")] {
            assert_eq!(brief(cell), said, "{cell}");
        }
    }

    #[test]
    fn a_line_has_gaps_where_numbers_are_missing() {
        let c = course(&item(Kind::Line, &[&["Mon", "10%"], &["Tue", ""], &["Wed", "40%"]]), Size::Answer);
        assert_eq!(c.lines, [vec![Some((0., 0.25)), None, Some((1., 1.))]]);
        assert_eq!(c.scale.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["0%", "10%", "20%", "30%", "40%"]);
        // Far from zero the scale does not begin there.
        assert!(course(&item(Kind::Line, &[&["a", "98"], &["b", "99"]]), Size::Answer).scale[0].1.starts_with("98"));
    }

    #[test]
    fn names_under_a_chart_are_those_that_fit() {
        assert_eq!((named(14, 10), named(3, 9), named(2, 0), named(7, 3), named(9, 3)), (vec![0, 2, 4, 6, 8, 10, 12], vec![0, 1, 2], vec![0, 1], vec![0, 3, 6], vec![0, 4, 8]));
    }

    #[test]
    fn columns_of_numbers_stand_to_the_right() {
        let t = item(Kind::Table, &[&["1", "12", "4 %", "x", ""], &["2", "", "5 %", "9", ""]]);
        assert_eq!(columns(&t).1, [1, 2]);
        let all = columns(&item(Kind::Table, &[&["Search index", "Words of every past message", &"x".repeat(400)]])).0;
        let least: Vec<f32> = all.iter().map(|c| (c.1 * 0.65).round()).collect();
        assert!(least[0] > wide("Search index") && least[1] < wide("Words of every") && least[2] == 150., "{least:?}");
    }
}
