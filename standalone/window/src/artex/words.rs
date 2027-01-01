//! The reports of Artex as text with headings, lists and tables. A tested site can write into them, so a picture or a link
//! stays the plain text that it is: nothing is loaded, and nothing can be clicked.

use crate::look::*;
use gpui_kit::base::SelectableText;
use gpui_kit::*;

/// So many parts are drawn. The saved file has all.
const MOST: usize = 500;

#[derive(Debug, PartialEq)]
enum Part {
    Head(usize, String),
    Item(String),
    Text(String),
    Code(String),
    Row(Vec<String>),
    Rule,
}

/// Without the marks for bold words and code, which are not drawn.
fn plain(text: &str) -> String {
    let text = text.trim().replace("**", "").replace('`', "");
    ["\\#", "\\>", "\\*", "\\_", "\\|"].iter().fold(text, |text, mark| text.replace(mark, &mark[1..]))
}

fn parts(text: &str) -> Vec<Part> {
    let mut all = vec![];
    let mut code: Option<(&str, Vec<&str>)> = None;
    for line in text.lines() {
        let bare = line.trim();
        if let Some((fence, mut lines)) = code.take() {
            // It ends with at least as many marks as it began with.
            if bare.starts_with(fence) && bare.chars().all(|c| fence.starts_with(c)) {
                all.push(Part::Code(lines.join("\n")));
            } else {
                lines.push(line);
                code = Some((fence, lines));
            }
            continue;
        }
        let marks = bare.len() - bare.trim_start_matches('`').len();
        let level = bare.len() - bare.trim_start_matches('#').len();
        if marks >= 3 {
            code = Some((&bare[..marks], vec![]));
        } else if (1..=6).contains(&level) && bare[level..].starts_with(' ') {
            all.push(Part::Head(level, plain(&bare[level..])));
        } else if let Some(item) = bare.strip_prefix("- ").or_else(|| bare.strip_prefix("* ")) {
            all.push(Part::Item(plain(item)));
        } else if bare.len() >= 3 && bare.chars().all(|c| c == '-') {
            all.push(Part::Rule);
        } else if bare.len() > 1 && bare.starts_with('|') {
            let cells: Vec<_> = bare.trim_matches('|').split('|').map(plain).collect();
            if !cells.iter().all(|c| !c.is_empty() && c.chars().all(|c| "-: ".contains(c))) {
                all.push(Part::Row(cells));
            }
        } else if !bare.is_empty() {
            all.push(Part::Text(plain(bare)));
        }
    }
    // One that was cut off.
    all.extend(code.map(|(_, lines)| Part::Code(lines.join("\n"))));
    all
}

/// `name` tells the texts of one page from those of another.
pub fn drawn(name: &str, text: &str) -> Div {
    let all = parts(text);
    let more = all.len().saturating_sub(MOST);
    let words = |i: usize, text: String| div().flex_1().min_w_0().text_size(px(12.5)).text_color(rgb(SOFT)).child(SelectableText::new(SharedString::from(format!("{name}-{i}")), text));
    let all = all.into_iter().take(MOST).enumerate().map(|(i, part)| match part {
        Part::Head(level, text) => div().pt(px(if level < 3 { 12. } else { 8. })).text_size(px(match level { 1 => 16., 2 => 14., _ => 13. })).font_weight(FontWeight::SEMIBOLD).child(text),
        Part::Item(text) => div().flex().gap_2().pl_1().child(small().child("•")).child(words(i, text)),
        Part::Text(text) => div().child(words(i, text)),
        Part::Code(text) => div().p_3().bg(rgb(INSET)).rounded(px(6.)).font_family(MONO).text_size(px(12.)).text_color(rgb(SOFT)).child(SelectableText::new(SharedString::from(format!("{name}-{i}")), text)),
        Part::Row(cells) => div().flex().gap_3().py_1().border_b_1().border_color(rgb(LINE)).children(cells.into_iter().enumerate().map(|(at, text)| words(i * 100 + at + MOST, text))),
        Part::Rule => div().my_2().h(px(1.)).bg(rgb(LINE)),
    });
    col().gap(px(6.)).children(all).children((more > 0).then(|| small().pt_2().child("The rest is too long to show here. The saved file has all of it.")))
}

#[cfg(test)]
mod tests {
    use super::{Part, parts};

    #[test]
    fn a_report_comes_apart_and_loads_nothing() {
        let text = "# One `two`\n\n- **Goal**: see\n| A | B |\n| --- | ---: |\n| High | 1 |\n---\n![x](http://site.test/a.png)\n\\# no head\n#no head\n```` http\n# GET /\n```\n````\n```\ncut";
        let [t, s] = [|t: &str| Part::Text(t.into()), |t: &str| Part::Code(t.into())];
        let want = [Part::Head(1, "One two".into()), Part::Item("Goal: see".into()), Part::Row(vec!["A".into(), "B".into()]), Part::Row(vec!["High".into(), "1".into()]), Part::Rule, t("![x](http://site.test/a.png)"), t("# no head"), t("#no head"), s("# GET /\n```"), s("cut")];
        assert_eq!(parts(text), want);
        assert_eq!(parts("|"), [t("|")]);
        assert!(parts("").is_empty());
    }
}
