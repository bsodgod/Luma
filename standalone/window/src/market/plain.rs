//! A text as it is, letter for letter: nothing is drawn as a heading or a link, and what cannot be seen is written out.

use crate::Luma;
use crate::look::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

/// So many letters are drawn before the person asks for the rest.
pub const FIRST: usize = 20_000;
/// More accents than this on one letter are in no language.
const PILE: usize = 4;
/// About as many letters are laid out as one piece.
const PIECE: usize = 1_500;
/// So many letters of a line are drawn, and so many of a text. With more of them the window would stand still.
const WIDE: usize = 20_000;
const MOST: usize = 200_000;
/// So long is a letter that is written out: `<U+200B>`.
const WRITTEN: usize = 8;
const PARTLY: &str = "It is too long to show all of it here. What is missing is where a … stands.";

/// A line of a text to point at. It is scrolled to once, when it is drawn for the first time.
#[derive(Clone)]
pub struct Mark {
    /// Counted from 1.
    line: usize,
    /// What scrolls the text.
    scroll: ScrollHandle,
    done: Rc<Cell<bool>>,
}

impl Mark {
    /// `scroll` is the handle of the part of the page that the text lies in (`track_scroll`).
    pub fn new(line: usize, scroll: &ScrollHandle) -> Self {
        Self { line, scroll: scroll.clone(), done: Default::default() }
    }
}

/// 64000 as "64,000".
pub fn commas(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Whether this letter leaves nothing on the screen, or changes the order of others.
fn hides(c: char) -> bool {
    match c {
        '\n' | '\t' => false,
        _ if c.is_control() => true,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}' => true,
        '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{fff9}'..='\u{fffb}' => true,
        '\u{e0000}'..='\u{e0fff}' => true,
        _ => false,
    }
}

/// Whether this one is drawn over or under the letter before it, as an accent.
fn piles(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{483}'..='\u{489}' | '\u{591}'..='\u{5c7}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{e31}' | '\u{e34}'..='\u{e3a}' | '\u{e47}'..='\u{e4e}')
        || matches!(c, '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}')
}

/// Whether this letter that nobody sees belongs between these two. Persian and the languages of India need one of the first
/// two to write some words, and at the third a long word can be cut.
fn parted(c: char, before: char, next: char) -> bool {
    let needs = |c: char| matches!(c, '\u{600}'..='\u{8ff}' | '\u{900}'..='\u{dff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefe}');
    if c == '\u{ad}' { before.is_alphabetic() && next.is_alphabetic() } else { needs(before) && needs(next) }
}

/// Letters that nobody sees and that belong to some words.
pub const PARTS: [char; 3] = ['\u{ad}', '\u{200c}', '\u{200d}'];

/// Whether a name has a letter that nobody sees. In a text some belong to the words, but two names that differ only in one of
/// them look the same.
pub fn hidden_in(name: &str) -> bool {
    unseen(name).next().is_some() || name.contains(&PARTS[..2]) || name.split(PARTS[2]).skip(1).any(|rest| rest.starts_with(char::is_alphanumeric))
}

/// The letters of a text that cannot be seen, and where they stand. So many accents on one letter that they would cover
/// the lines around it count too. Those that only give an emoji its look do not, nor does the mark at the very start by
/// which some programs know the kind of a file.
pub fn unseen(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    // The last one that can be seen, how many letters the flag of a part of a country may still have, and the one before.
    let (mut base, mut flag, mut last, mut pile) = ('\0', 0, '\0', 0);
    text.char_indices().filter(move |&(at, c)| {
        let before = std::mem::replace(&mut last, c);
        pile = if hides(c) { pile } else if piles(c) { pile + 1 } else { 0 };
        let picture = |c: char| matches!(c, '\u{a9}' | '\u{ae}' | '\u{203c}'..='\u{3299}' | '\u{1f000}'..='\u{1faff}');
        let fine = match c {
            _ if pile > PILE => false,
            _ if !hides(c) => {
                (base, flag) = (c, if c == '\u{1f3f4}' { 6 } else { 0 });
                true
            }
            '\u{feff}' => at == 0,
            // The end of a line on Windows.
            '\r' => text[at + 1..].starts_with('\n'),
            '\u{fe0e}' | '\u{fe0f}' => before == base && (picture(base) || base.is_ascii_digit() || matches!(base, '#' | '*')),
            '\u{200d}' if picture(base) => text[at + c.len_utf8()..].chars().next().is_some_and(picture),
            '\u{200c}' | '\u{200d}' | '\u{ad}' => before == base && text[at + c.len_utf8()..].chars().next().is_some_and(|next| parted(c, base, next)),
            '\u{e0020}'..='\u{e007f}' if flag > 0 => {
                flag -= 1;
                true
            }
            _ => false,
        };
        !fine
    })
}

/// The text with those letters written out, and where that was done.
fn told(text: &str) -> (String, Vec<Range<usize>>) {
    let (mut out, mut marks, mut from) = (String::with_capacity(text.len()), vec![], 0);
    for (at, c) in unseen(text) {
        out.push_str(&text[from..at]);
        let start = out.len();
        out.push_str(&format!("<U+{:04X}>", c as u32));
        marks.push(start..out.len());
        from = at + c.len_utf8();
    }
    out.push_str(&text[from..]);
    (out, marks)
}

/// The text with every letter that cannot be seen written out, such as `<U+200B>`.
pub fn seen(text: &str) -> String {
    told(text).0
}

/// How long this line is once it is drawn, up to `WIDE`, and where it has to end if it is longer.
fn width(line: &str) -> (usize, Option<usize>) {
    let (mut size, mut hidden) = (0, unseen(line).map(|(at, _)| at).peekable());
    for (at, _) in line.char_indices() {
        let letter = if hidden.next_if_eq(&at).is_some() { WRITTEN } else { 1 };
        if size + letter > WIDE {
            return (size, Some(at));
        }
        size += letter;
    }
    (size, None)
}

/// What of a text can be drawn, and whether that leaves something out. The lines keep their numbers.
fn drawable(text: &str) -> (Cow<'_, str>, bool) {
    if text.len() * WRITTEN <= WIDE {
        return (text.into(), false);
    }
    let (mut out, mut partly, mut room) = (String::new(), false, MOST);
    for line in text.split_inclusive('\n') {
        let (size, end) = width(line);
        if size > room {
            return ((out + "…").into(), true);
        }
        room -= size;
        match end {
            Some(end) => {
                partly = true;
                out.extend([&line[..end], "…", if line.ends_with('\n') { "\n" } else { "" }]);
            }
            None => out.push_str(line),
        }
    }
    (out.into(), partly)
}

/// How many lines at the start of a text are its head, with the two that stand around it.
fn head(lines: &[&str]) -> usize {
    let first = lines.first().is_some_and(|l| l.trim_start_matches('\u{feff}').trim_end() == "---");
    if first { lines.iter().skip(1).position(|l| l.trim_end() == "---").map_or(0, |i| i + 2) } else { 0 }
}

/// The lines that are drawn, and how many letters follow them.
fn cut(words: &str, whole: bool, mark: usize) -> (Vec<&str>, usize) {
    let all: Vec<&str> = words.split_inclusive('\n').collect();
    let mut count = 0;
    let room = all.iter().take_while(|line| {
        count += line.chars().count();
        count <= FIRST
    }).count();
    // One line can be longer than all that is drawn at first. What is pointed at is always drawn.
    let most = room.max(1).max(mark.min(all.len()));
    if whole || most >= all.len() {
        return (all, 0);
    }
    let left = all[most..].iter().map(|l| l.chars().count()).sum();
    (all[..most].to_vec(), left)
}

/// Lines that are drawn as one, up to the one that is pointed at or left out.
fn pieces<'a>(lines: &[&'a str], alone: impl Fn(usize) -> bool) -> Vec<(usize, Vec<&'a str>)> {
    let mut all: Vec<(usize, Vec<&str>)> = vec![];
    let mut size = 0;
    for (i, line) in lines.iter().enumerate() {
        match all.last_mut() {
            Some((_, piece)) if size < PIECE && !alone(i) && !alone(i - 1) => piece.push(line),
            _ => {
                size = 0;
                all.push((i, vec![line]));
            }
        }
        size += line.len();
    }
    all
}

/// Without the end of its last line. An empty line before it stays, and so does anything else that nobody sees.
fn closed(piece: &str) -> &str {
    piece.strip_suffix("\r\n").or(piece.strip_suffix('\n')).unwrap_or(piece)
}

/// Draws a text. `out` are the lines of its head that Luma does not pass on, and `mark` is the line to point at. After
/// 20,000 letters a button calls `more`, which has to see to it that `whole` is true the next time.
pub fn text(id: &str, words: &str, out: &[String], mark: Option<&Mark>, whole: bool, more: impl Fn(&mut Luma, &mut Window, &mut Context<Luma>) + 'static, cx: &mut Context<Luma>) -> AnyElement {
    let (words, partly) = drawable(words);
    let (lines, left) = cut(&words, whole, mark.map_or(0, |m| m.line));
    let head = head(&lines);
    let dropped = |i: usize| i < head && out.iter().any(|o| o.trim_end() == lines[i].trim_end());
    let marked = |i: usize| mark.is_some_and(|m| m.line == i + 1);
    let odd = HighlightStyle { color: Some(rgb(WAIT).into()), ..Default::default() };
    let drawn = pieces(&lines, |i| dropped(i) || marked(i)).into_iter().map(|(at, piece)| {
        let (said, odds) = told(closed(&piece.concat()));
        // A line without anything still has its height.
        let said = if said.is_empty() { " ".into() } else { said };
        let words = StyledText::new(said).with_highlights(odds.into_iter().map(|at| (at, odd)));
        let gone = dropped(at).then(|| small().flex_none().child("Luma leaves this line out"));
        let here = mark.filter(|_| marked(at)).cloned();
        div()
            .relative()
            .flex()
            .flex_wrap()
            .gap_x_3()
            .child(div().min_w_0().max_w_full().when(gone.is_some(), |d| d.text_color(rgb(DIM)).line_through()).child(words))
            .children(gone)
            .when(here.is_some(), |d| d.mx(px(-8.)).px(px(6.)).border_l_2().border_color(rgb(WAIT)).bg(rgba(WAIT << 8 | 0x1c)))
            .children(here.map(seek))
    });
    let rest = (left > 0).then(|| {
        let name = format!("Show the rest ({} more letters)", commas(left));
        div().flex().pt_2().child(button(SharedString::from(format!("{id}-rest")), name).outline().on_click(cx.listener(move |this, _, window, cx| more(this, window, cx))))
    });
    let body = col().w_full().min_w_0().font_family(MONO).text_size(px(12.)).line_height(relative(1.55)).text_color(rgb(SOFT)).children(drawn);
    let partly = partly.then(|| small().pb_2().child(PARTLY));
    col().id(SharedString::from(id.to_string())).w_full().min_w_0().children(partly).child(body).children(rest).into_any_element()
}

/// Nothing to see: it scrolls to where it lies, once.
fn seek(mark: Mark) -> impl IntoElement {
    canvas(
        move |place, window, _| {
            if !mark.done.replace(true) {
                let scroll = mark.scroll.clone();
                window.on_next_frame(move |window, _| {
                    // A third of the way down, so that what stands before it can be read too.
                    let (view, now) = (scroll.bounds(), scroll.offset());
                    let to = now.y + view.top() + view.size.height / 3. - place.top();
                    scroll.set_offset(point(now.x, to.min(px(0.)).max(-scroll.max_offset().y)));
                    window.refresh();
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::{FIRST, MOST, WIDE, closed, commas, cut, drawable, head, pieces, seen, told, unseen};

    #[test]
    fn an_empty_line_at_the_end_of_a_piece_stays() {
        assert_eq!(["a\n\n", "a\r\n\r\n", "a\r\n", "\n", "a\r"].map(closed), ["a\n", "a\r\n", "a", "", "a\r"]);
    }

    #[test]
    fn what_cannot_be_seen_is_written_out() {
        let tag = '\u{e0041}';
        assert_eq!(seen("Read\u{202e}this\u{200b} now"), "Read<U+202E>this<U+200B> now");
        assert_eq!(seen(&format!("a{tag}b\u{1b}[0m\r")), "a<U+E0041>b<U+001B>[0m<U+000D>");
        assert_eq!(seen("[a](https://b.example) **c**\r\n\td"), "[a](https://b.example) **c**\r\n\td");
        assert_eq!(unseen(&format!("ab{tag}")).collect::<Vec<_>>(), [(2, tag)]);
    }

    #[test]
    fn what_gives_an_emoji_its_look_is_fine() {
        let scotland: String = "\u{1f3f4}".chars().chain("gbsct".bytes().map(|b| char::from_u32(0xe0000 + u32::from(b)).unwrap())).chain(['\u{e007f}']).collect();
        for text in ["\u{26a0}\u{fe0f} Careful", "1\u{fe0f}\u{20e3}", "\u{1f468}\u{200d}\u{1f4bb}", "\u{feff}---", &scotland] {
            assert_eq!(seen(text), text);
        }
        // The same letters behind words carry something along.
        assert_eq!(seen("a\u{fe0f}b\u{200d}c"), "a<U+FE0F>b<U+200D>c");
        assert_eq!(seen("\u{26a0}\u{fe0f}\u{fe0f}"), "\u{26a0}\u{fe0f}<U+FE0F>");
        assert_eq!(seen("x\u{feff}"), "x<U+FEFF>");
        assert_eq!(unseen(&(scotland + "\u{e0041}\u{e0042}")).count(), 2);
    }

    #[test]
    fn accents_cover_nothing() {
        let (word, tower) = ("Vie\u{302}\u{323}t \u{5d1}\u{5bc}\u{5b0}\u{596}", format!("e{}f\u{301}", "\u{301}".repeat(7)));
        assert_eq!((seen(word).as_str(), seen(&tower)), (word, format!("e{}{}f\u{301}", "\u{301}".repeat(4), "<U+0301>".repeat(3))));
        // Nor with letters between them that cannot be seen.
        assert_eq!(unseen(&"\u{20e3}\u{fe0f}".repeat(9)).filter(|(_, c)| *c == '\u{20e3}').count(), 5);
    }

    #[test]
    fn a_long_text_ends_with_what_is_left() {
        let words = "é".repeat(99) + "\n";
        let long = words.repeat(375);
        let (lines, left) = cut(&long, false, 0);
        assert_eq!((lines.len() * 100, left), (FIRST, 17_500));
        assert_eq!(cut(&long, true, 0).1, 0);
        // The line that is pointed at is there, wherever it stands.
        assert_eq!(cut(&long, false, 300).0.len(), 300);
        assert_eq!((cut("", false, 0).0.len(), cut(&"x".repeat(FIRST * 2), false, 9)), (0, (vec!["x".repeat(FIRST * 2).as_str()], 0)));
        assert_eq!([commas(7), commas(17_500), commas(1_234_567)], ["7", "17,500", "1,234,567"]);
    }

    #[test]
    fn no_text_is_too_much_to_draw() {
        assert_eq!(drawable("one\ntwo"), ("one\ntwo".into(), false));
        // A line of ten million letters. The ones around it stay, and keep their numbers.
        let long = format!("one\n{}\nthree\n", "\u{fc}".repeat(10_000_000));
        let (text, partly) = drawable(&long);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!((lines.len(), lines[0], lines[1].chars().count(), lines[1].ends_with('…'), lines[2], partly), (3, "one", WIDE + 1, true, "three", true));
        let much = "some words\n".repeat(100_000);
        let (text, partly) = drawable(&much);
        assert!(partly && text.len() <= MOST + 3 && text.ends_with("some words\n…"));
        let much = &much[..60_000];
        assert_eq!(drawable(much), (much.into(), false));
        // A letter that nobody sees takes as much as what is written for it.
        for hidden in ["\u{200b}".repeat(400_000), "a\u{202e}\n".repeat(400_000), "\u{e0041}".repeat(3_000) + "\n", format!("e{}", "\u{301}".repeat(300_000))] {
            let (text, partly) = drawable(&hidden);
            assert!(partly && told(&text).0.chars().count() <= MOST + MOST / 8);
        }
    }

    #[test]
    fn a_head_ends_where_it_says_so() {
        assert_eq!([head(&["---\n", "name: a\n", "---\n", "b"]), head(&["---\n", "a"]), head(&["a", "---"]), head(&[])], [3, 0, 0, 0]);
    }

    #[test]
    fn a_line_that_is_pointed_at_stands_alone() {
        let lines = ["a\n", "b\n", "c\n", "d\n"];
        let firsts = |alone: usize| pieces(&lines, |i| i == alone).into_iter().map(|(at, piece)| (at, piece.len())).collect::<Vec<_>>();
        assert_eq!((firsts(9), firsts(0), firsts(2)), (vec![(0, 4)], vec![(0, 1), (1, 3)], vec![(0, 2), (2, 1), (3, 1)]));
    }
}
