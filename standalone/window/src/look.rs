//! Luma's colors and the small pieces every page is built from. Sizes are the ones in `ui/hub.css`.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Sizable as _, Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::Cell;

pub const INSET: u32 = 0x0e0e0f;
pub const RAIL: u32 = 0x101011;
pub const BODY: u32 = 0x141415;
pub const RAISED: u32 = 0x202023;
pub const HOVER: u32 = 0x26262b;
pub const LINE: u32 = 0x2b2b30;
pub const EDGE: u32 = 0x3b3b40;
pub const TEXT: u32 = 0xf2f3f7;
pub const SOFT: u32 = 0xc6c6ce;
pub const DIM: u32 = 0xa0a0ab;
/// The person: what they chose, and what they can press first. Models have colors, see `maker`.
pub const LIGHT: u32 = 0xe6eaff;
/// What stands on `LIGHT`.
pub const DARK: u32 = 0x1c1d28;
/// Around what has the focus.
pub const RING: u32 = 0xbdcbf9;
/// It waits for an answer, or needs a look.
pub const WAIT: u32 = 0xf7b955;
pub const GOOD: u32 = 0x5bd6a0;
pub const BAD: u32 = 0xf08a8a;
pub const MONO: &str = "Cascadia Mono";
/// The lettering of road signs and lens barrels, for names of pages and large numbers.
pub const SIGN: &str = "Bahnschrift";

/// The color of who made a model, by words in its name or its provider's: the place in the spectrum.
const MAKERS: [(&[&str], f32); 9] = [
    (&["claude", "anthropic"], 18.),
    (&["mistral", "codestral", "devstral"], 40.),
    (&["gpt", "openai", "codex", "o3", "o4"], 158.),
    (&["kimi", "moonshot"], 186.),
    (&["gemini", "google", "antigravity", "gemma"], 214.),
    (&["deepseek"], 236.),
    (&["llama", "muse", "meta"], 262.),
    (&["grok", "xai"], 288.),
    (&["qwen", "alibaba"], 318.),
];

/// Who made a model, as far as its name tells.
#[derive(Debug, PartialEq)]
pub enum Maker {
    /// One of `MAKERS`.
    Known(usize),
    /// The first word of its name, so that "mock" and "mock-1" are the same.
    Stranger(String),
}

pub fn whose(model: &str) -> Maker {
    let name = model.to_lowercase();
    // The model says more than who sells it: "github-copilot/claude-…" is a Claude.
    let own = name.rsplit('/').next().unwrap_or(&name);
    let find = |text: &str| MAKERS.iter().position(|(words, _)| words.iter().any(|w| text.contains(w)));
    let word = own.split(|c: char| !c.is_alphabetic()).find(|w| !w.is_empty()).unwrap_or(own);
    find(own).or_else(|| find(&name)).map_or_else(|| Maker::Stranger(word.into()), Maker::Known)
}

/// Who made it shows in its color, everywhere. A stranger always gets the same one.
pub fn maker(model: &str) -> u32 {
    hue(match whose(model) {
        Maker::Known(i) => MAKERS[i].1,
        Maker::Stranger(word) => (word.bytes().fold(7u32, |sum, b| sum.wrapping_mul(31).wrapping_add(b.into())) % 24) as f32 * 15.,
    })
}

/// A color of the spectrum, by its place in degrees. All are as strong and as light.
pub fn hue(place: f32) -> u32 {
    let color = Rgba::from(hsla(place / 360., 0.68, 0.68, 1.));
    [color.r, color.g, color.b].iter().fold(0, |all, part| all << 8 | (part * 255.).round() as u32)
}

/// How wide and high the window is, and how wide the page in it. What is drawn changes with it, by the rules for small widths in `ui/hub.css`.
#[derive(Clone, Copy)]
pub struct Room {
    pub window: f32,
    pub high: f32,
    pub page: f32,
}

thread_local!(static ROOM: Cell<Room> = const { Cell::new(Room { window: 1180., high: 760., page: 984. }) });

impl Room {
    pub fn now() -> Self {
        ROOM.get()
    }

    /// Set before a page is drawn.
    pub fn set(self) {
        ROOM.set(self);
    }

    /// The window is small.
    pub fn tight(self) -> bool {
        self.window <= 760.
    }

    /// The sidebar has room for its icons only.
    pub fn icons(self) -> bool {
        self.window <= 640.
    }

    /// Two things do not fit side by side on the page.
    pub fn stacked(self) -> bool {
        self.page <= 480.
    }

    /// How wide the sidebar is.
    pub fn rail(self) -> f32 {
        match self.window {
            _ if self.icons() => 46.,
            ..=760. => 148.,
            _ => 208.,
        }
    }

    /// The width of what stands beside a page's main part: usually, on a narrow page, and in a small window.
    pub fn side(self, usual: f32, narrow: f32, tight: f32) -> Pixels {
        px(if self.tight() { tight } else if self.page <= 780. { narrow } else { usual })
    }
}

pub fn row() -> Div {
    div().flex().items_center()
}

pub fn col() -> Div {
    div().flex().flex_col()
}

/// Quiet small text.
pub fn small() -> Div {
    div().text_size(px(11.5)).text_color(rgb(DIM))
}

pub fn mono() -> Div {
    small().font_family(MONO)
}

pub fn dot(color: u32) -> Div {
    div().flex_none().size(px(7.)).rounded_full().bg(rgb(color))
}

pub fn panel() -> Div {
    col().rounded(px(9.)).border_1().border_color(rgb(LINE)).bg(rgb(RAISED))
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).small().h(px(24.)).px(px(9.))
}

/// A small choice that can be on.
pub fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> impl StatefulInteractiveElement + Styled + IntoElement {
    let label = label.into();
    choice(div().id(id))
        .test_support()
        .aria_label(label.clone())
        .flex_none()
        .px_2()
        .py(px(4.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(if on { LIGHT } else { EDGE }))
        .bg(rgb(if on { HOVER } else { RAISED }))
        .text_size(px(11.5))
        .text_color(rgb(if on { TEXT } else { SOFT }))
        .cursor_pointer()
        .hover(|d| d.text_color(rgb(TEXT)))
        .child(label)
}

pub fn chips() -> Div {
    div().flex().flex_wrap().gap(px(5.))
}

/// A column of a table: the share it takes, and the least it needs.
pub type Column = (f32, f32);

/// How narrow a column gets.
fn narrowest((share, least): Column) -> f32 {
    // Next to the chat a page is narrow, so a column with a share may get smaller than it would like.
    if share > 0. { least * 0.65 } else { least }
}

pub fn cell(column: Column) -> Div {
    let cell = div().min_w(px(narrowest(column))).flex_shrink_0();
    if column.0 > 0. { cell.flex_basis(px(0.)).flex_grow(column.0) } else { cell.w(px(column.1)) }
}

/// How narrow a table gets: its columns, what is between them, and its edges.
pub fn narrowest_table(columns: &[Column]) -> f32 {
    columns.iter().map(|c| narrowest(*c)).sum::<f32>() + 10. * (columns.len() + 1) as f32
}

/// A line of a table. The caller puts the cells in.
pub fn line(id: impl Into<ElementId>) -> Stateful<Div> {
    row().id(id).gap(px(10.)).px(px(10.)).py(px(9.)).border_t_1().border_color(rgb(LINE)).hover(|d| d.bg(rgb(HOVER)))
}

/// The last column is its buttons, or a number, so it stands to the right.
pub fn table(columns: &[Column], heads: &[&str], rows: Vec<AnyElement>, empty: impl Into<SharedString>) -> Div {
    numbers(columns, heads, &[heads.len() - 1], rows, empty)
}

/// A table in which the columns in `right` stand to the right. It scrolls sideways when the page is too narrow for it.
pub fn numbers(columns: &[Column], heads: &[&str], right: &[usize], rows: Vec<AnyElement>, empty: impl Into<SharedString>) -> Div {
    let head = heads.iter().enumerate().map(|(i, name)| cell(columns[i]).when(right.contains(&i), |d| d.text_right()).child(name.to_string()));
    let none = rows.is_empty().then(|| div().p_6().text_center().border_t_1().border_color(rgb(LINE)).text_color(rgb(DIM)).child(empty.into()));
    let all = col()
        .min_w(px(narrowest_table(columns)))
        .child(row().items_start().gap(px(10.)).px(px(10.)).py_2().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(DIM)).children(head))
        .children(rows);
    // Without the restriction the wheel would move the table sideways, and not the page.
    let wide = div().id(SharedString::from(format!("table-{}", heads.join("-")))).overflow_x_scroll().restrict_scroll_to_axis().child(all);
    panel().flex_none().overflow_hidden().child(wide).children(none)
}

/// Two lines in one cell: what it is, and more about it.
pub fn pair(main: impl Into<SharedString>, more: impl Into<SharedString>) -> Div {
    col().min_w_0().child(div().truncate().font_weight(FontWeight::MEDIUM).child(main.into())).child(small().truncate().child(more.into()))
}

/// A model or an account by name, with the color of its maker.
pub fn made(by: &str, name: impl IntoElement) -> Div {
    row().min_w_0().gap_2().child(dot(maker(by))).child(div().min_w_0().flex_1().child(name))
}

/// The head of a part of a page.
pub fn section(title: impl Into<SharedString>, more: impl IntoElement) -> Div {
    row()
        .flex_none()
        .justify_between()
        .gap_2()
        .pt(px(20.))
        .pb(px(10.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
        .child(more)
}

/// A page that scrolls as a whole.
pub fn scrolled(id: &'static str, page: impl IntoElement) -> AnyElement {
    // Without the restriction a sideways movement would go on as a downward one.
    let page = div().id(id).size_full().overflow_y_scroll().restrict_scroll_to_axis().map(|d| if Room::now().tight() { d.px(px(10.)).pt(px(10.)).pb(px(20.)) } else { d.px(px(22.)).pt(px(18.)).pb(px(40.)) }).child(page);
    page.into_any_element()
}

/// A page that fills its place and scrolls only inside its parts.
pub fn studio() -> Div {
    col().size_full().map(|d| match Room::now().window {
        ..=520. => d.px_2().py(px(6.)),
        ..=760. => d.px(px(10.)).pt_2().pb(px(10.)),
        _ => d.px(px(22.)).pt(px(18.)).pb(px(18.)),
    })
}

/// Holds a list and the reader beside it. On a narrow page the list stands above.
pub fn split() -> Div {
    div().flex().when(Room::now().stacked(), |d| d.flex_col()).flex_1().min_h_0().overflow_hidden().rounded(px(9.)).border_1().border_color(rgb(LINE))
}

/// The list of a split, under the field that searches it. The caller puts the rest in.
pub fn aside(find: &Entity<InputState>) -> Div {
    let room = Room::now();
    let find = div().flex_none().p(px(if room.stacked() { 6. } else { 10. })).border_b_1().border_color(rgb(LINE)).child(Input::new(find).bg(rgb(INSET)));
    let list = col().flex_none().bg(rgb(RAIL)).border_color(rgb(LINE)).child(find);
    // In a low window the reader still gets half of the height.
    if room.stacked() { list.w_full().h(px(150.)).max_h(relative(0.5)).border_b_1() } else { list.w(room.side(280., 190., 175.)).h_full().border_r_1() }
}

/// The reader of a split.
pub fn reader() -> Div {
    col().flex_1().min_w_0().min_h_0().h_full().bg(rgb(BODY))
}

/// Something to click that is no button, for the keyboard too: Tab stops at it, a ring shows that, and Enter clicks it.
/// The ring is inside, where nothing around it cuts it off.
pub fn keyed<E: InteractiveElement>(thing: E) -> E {
    thing.tab_index(0).focus_visible(|d| d.shadow(vec![BoxShadow::new(px(0.), px(0.), rgb(RING).into()).spread_radius(px(2.)).inset()]))
}

/// The same for a choice. As on a button, the mouse does not take the cursor out of a text.
pub fn choice<E: InteractiveElement>(thing: E) -> E {
    keyed(thing).on_any_mouse_down(|_, window, _| window.prevent_default())
}

/// How many bytes of a text are laid out at most. With a spinner beside it this is done anew for every picture.
pub const LENGTHY: usize = 20_000;

/// The start of a text, up to the end of a line if one is near, and how many letters come after it.
pub fn first_part(text: &str, most: usize) -> (&str, usize) {
    if text.len() <= most {
        return (text, 0);
    }
    let start = &text[..text.floor_char_boundary(most)];
    let end = start.rfind('\n').filter(|end| *end >= most / 2).unwrap_or(start.len());
    (&text[..end], text[end..].chars().count())
}

/// What stands under the first part of a text.
pub fn rest_of(more: usize) -> Option<String> {
    (more > 0).then(|| format!("The first part of a long text. {more} more letters are not shown."))
}

/// Holds the parts of one choice, side by side.
pub fn segment() -> Div {
    row().flex_none().gap(px(2.)).p(px(2.)).rounded(px(7.)).border_1().border_color(rgb(LINE)).bg(rgb(INSET))
}

pub fn part(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> impl StatefulInteractiveElement + ParentElement + Styled + IntoElement {
    let label = label.into();
    choice(div().id(id))
        .test_support()
        .aria_label(label.clone())
        .px(px(10.))
        .py(px(3.))
        .rounded(px(5.))
        .text_size(px(12.))
        .text_color(rgb(if on { TEXT } else { DIM }))
        .when(on, |d| d.bg(rgb(HOVER)).font_weight(FontWeight::MEDIUM))
        .cursor_pointer()
        .hover(|d| d.text_color(rgb(TEXT)))
        .child(label)
}

/// A line of a list beside a reader. The caller puts its content in.
pub fn entry(id: impl Into<ElementId>, on: bool) -> impl StatefulInteractiveElement + Styled + ParentElement + IntoElement {
    div()
        .id(id)
        .test_support()
        .flex_none()
        .relative()
        .overflow_hidden()
        .px(px(9.))
        .py(px(7.))
        .rounded(px(6.))
        .cursor_pointer()
        .when(on, |d| d.bg(rgb(HOVER)).child(div().absolute().left_0().top_0().bottom_0().w(px(2.)).bg(rgb(LIGHT))))
        .hover(|d| d.bg(rgb(HOVER)))
}

/// A setting: what it is, what it does, and its switch or button.
pub fn setting(title: impl Into<SharedString>, about: impl Into<SharedString>, control: impl IntoElement) -> Div {
    labeled(col().child(div().font_weight(FontWeight::MEDIUM).child(title.into())).child(small().child(about.into())), control).py_2()
}

/// Words with what they are about at their right, or under them when both do not fit in a line.
pub fn labeled(words: Div, control: impl IntoElement) -> Div {
    row().flex_none().flex_wrap().justify_between().gap_x_4().gap_y_2().child(words.flex_1().min_w(px(180.))).child(div().flex_none().max_w_full().child(control))
}

/// Figures in one strip: what it counts, how many, and the color when it is worth a look.
pub fn figures(all: Vec<(String, SharedString, u32)>) -> Div {
    let room = Room::now();
    let (high, tiny, columns) = if room.tight() { (15., 10., 3) } else { (21., 11.5, all.len()) };
    let columns = if room.page <= 620. { columns.min(3) } else { columns };
    let one = |(i, (value, label, color)): (usize, (String, SharedString, u32))| {
        let line = i % columns > 0;
        col().min_w_0().px(px(if room.tight() { 8. } else { 16. })).when(line, |d| d.border_l_1().border_color(rgb(LINE))).child(div().truncate().font_family(SIGN).text_size(px(high)).text_color(rgb(color)).child(value)).child(small().truncate().text_size(px(tiny)).child(label))
    };
    div().flex_none().child(div().grid().grid_cols(columns as u16).gap_y_2().py(px(if room.tight() { 6. } else { 10. })).ml(px(if room.tight() { -8. } else { -16. })).children(all.into_iter().enumerate().map(one)))
}

/// The larger head, for the pages made of cards and parts: what it is, one line about it, and its buttons.
pub fn heading(title: impl Into<SharedString>, about: impl Into<SharedString>, more: impl IntoElement) -> Div {
    let about: SharedString = about.into();
    let words = col().gap(px(2.)).child(div().font_family(SIGN).text_size(px(17.)).child(title.into())).children((!about.is_empty()).then(|| say(about)));
    labeled(words, more).pt(px(30.)).pb(px(12.))
}

/// A sentence that explains.
pub fn say(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.5)).text_color(rgb(DIM)).child(text.into())
}

/// A button of a page. `button` is the small one, for bars and dialogs.
pub fn press(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).h(px(30.)).px(px(12.))
}

/// One thing of a few, with all there is to say about it.
pub fn tile() -> Div {
    let tight = Room::now().tight();
    col().min_w_0().rounded(px(12.)).bg(rgb(RAISED)).p(px(if tight { 12. } else { 18. }))
}

/// How many things of this width fit next to each other on the page.
pub fn across(least: f32, most: usize) -> usize {
    let room = Room::now();
    let inside = room.page - if room.tight() { 20. } else { 44. };
    (((inside + 14.) / (least + 14.)) as usize).clamp(1, most)
}

/// Things side by side, as many as fit.
pub fn tiles(least: f32, most: usize, all: impl IntoIterator<Item = AnyElement>) -> Div {
    div().grid().grid_cols(across(least, most) as u16).gap(px(14.)).children(all)
}

/// A model by name, on the color of its maker.
pub fn pill(by: &str, name: impl Into<SharedString>) -> Div {
    let color = maker(by);
    row().min_w_0().gap(px(6.)).pl(px(8.)).pr(px(10.)).py(px(2.)).rounded_full().bg(rgba(color << 8 | 0x24)).child(dot(color)).child(div().min_w_0().truncate().text_size(px(12.5)).child(name.into()))
}

/// Says why there is nothing.
pub fn empty(text: impl Into<SharedString>) -> Div {
    div().px(px(18.)).py(px(28.)).text_center().text_color(rgb(DIM)).border_1().border_dashed().border_color(rgb(EDGE)).rounded(px(8.)).child(text.into())
}

pub fn tag(text: impl Into<SharedString>) -> Div {
    div().flex_none().px(px(6.)).py(px(1.)).rounded(px(4.)).border_1().border_color(rgb(EDGE)).bg(rgb(RAISED)).text_size(px(11.)).text_color(rgb(SOFT)).child(text.into())
}

/// A bar filled up to `part` of 1.
pub fn meter(part: f32, color: u32) -> Div {
    div().h(px(6.)).w_full().rounded_full().overflow_hidden().bg(rgb(HOVER)).child(div().h_full().rounded_full().w(relative(part.clamp(0., 1.))).when(part > 0., |d| d.min_w(px(6.))).bg(rgb(color)))
}

/// The color of a limit that is nearly used up.
pub fn fullness(percent: f32) -> Option<u32> {
    match percent {
        85.0.. => Some(BAD),
        60.0.. => Some(0xe1d22a),
        _ => None,
    }
}

pub fn field(label: impl Into<SharedString>, content: impl IntoElement) -> Div {
    col().gap(px(5.)).child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(SOFT)).child(label.into())).child(content)
}

/// The last part of a folder's path.
pub fn folder(path: &str) -> String {
    path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

/// 1234 as "1.2k".
pub fn count(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..100_000 => format!("{:.1}k", n as f64 / 1e3),
        100_000..1_000_000 => format!("{}k", n / 1_000),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

pub fn paint(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |t| {
        t.font_size = px(13.);
        t.font_family = "Segoe UI Variable Text".into();
        t.mono_font_size = px(12.);
        t.mono_font_family = MONO.into();
        // Below the header, whose buttons it would cover.
        t.notification.margins.top = px(86.);
        t.notification.width = px(340.);
        t.background = rgb(BODY).into();
        t.foreground = rgb(TEXT).into();
        t.title_bar = rgb(RAIL).into();
        t.title_bar_border = rgb(LINE).into();
        t.border = rgb(LINE).into();
        t.input = rgb(EDGE).into();
        t.ring = rgb(RING).into();
        t.caret = rgb(LIGHT).into();
        t.selection = rgba(0x9fb4d655).into();
        t.muted = rgb(INSET).into();
        t.muted_foreground = rgb(DIM).into();
        t.accent = rgb(HOVER).into();
        t.accent_foreground = rgb(TEXT).into();
        t.primary = rgb(LIGHT).into();
        t.primary_hover = rgb(0xffffff).into();
        t.primary_active = rgb(0xcfd4dc).into();
        t.primary_foreground = rgb(DARK).into();
        t.button_primary = t.primary;
        t.button_primary_hover = t.primary_hover;
        t.button_primary_active = t.primary_active;
        t.button_primary_foreground = t.primary_foreground;
        t.popover = rgb(RAISED).into();
        t.popover_foreground = rgb(TEXT).into();
        t.secondary = rgb(RAISED).into();
        t.secondary_hover = rgb(HOVER).into();
        t.secondary_active = rgb(EDGE).into();
        t.link = rgb(LIGHT).into();
        t.link_hover = rgb(0xffffff).into();
    });
}

#[cfg(test)]
mod tests {
    use super::{first_part, maker, narrowest_table, rest_of};

    #[test]
    fn a_long_text_shows_its_start() {
        assert_eq!((first_part("one\ntwo", 7), rest_of(0)), (("one\ntwo", 0), None));
        // At the end of a line if one is near, or in the line, but never in a letter.
        assert_eq!(first_part("one\ntwo", 6), ("one", 4));
        assert_eq!(first_part("a\nbcdefgh", 8), ("a\nbcdefg", 1));
        assert_eq!(first_part("😀😀😀", 9), ("😀😀", 1));
        let line = "x".repeat(1_000_000);
        assert_eq!((first_part(&line, 20_000).0.len(), first_part(&line, 20_000).1), (20_000, 980_000));
    }

    #[test]
    fn a_table_knows_when_it_has_to_scroll() {
        assert_eq!(narrowest_table(&[(1., 100.), (0., 60.)]), 65. + 60. + 30.);
    }

    #[test]
    fn a_color_says_who_made_the_model() {
        assert_eq!(maker("anthropic/claude-haiku-5-5"), maker("github-copilot/claude-opus-5-6"));
        assert_eq!(maker("openai-codex/gpt-6-luna"), maker("gpt-5.4"));
        assert_ne!(maker("google/gemini-pro"), maker("claude"));
        assert_eq!(maker("mock"), maker("mock/mock-1"));
    }
}
