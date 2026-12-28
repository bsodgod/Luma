//! What differs between two versions of a text, written as a patch, for that is what the window can draw.

use super::super::plain::{FIRST, seen};
use std::fmt::Write as _;

/// So many lines of each side are compared. The table over them takes 18 MB.
const LINES: usize = 3_000;
/// So many letters are drawn if somebody asks for all of them. One line never has more than `FIRST`.
const ALL: usize = 200_000;
/// So many lines that are the same stand around a change.
const AROUND: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Both,
    Old,
    New,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Compared {
    /// The patch, how long each of its lines is, and whether some of it was left out.
    Patch(String, Vec<usize>, bool),
    /// Only how the lines end is different.
    Same,
    /// The letters differ, and what is drawn of them does not.
    Alike,
    TooLong,
}

/// Each line with the side it stands on. What was taken out stands before what came in its place.
fn lines<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<(Side, &'a str)> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    // How many lines the rests of both have in common, by where these begin.
    let wide = b.len() + 1;
    let mut common = vec![0u16; (a.len() + 1) * wide];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i * wide + j] = if a[i] == b[j] { common[(i + 1) * wide + j + 1] + 1 } else { common[(i + 1) * wide + j].max(common[i * wide + j + 1]) };
        }
    }
    let mut all: Vec<_> = old[..start].iter().map(|line| (Side::Both, *line)).collect();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        match () {
            _ if i < a.len() && j < b.len() && a[i] == b[j] => {
                all.push((Side::Both, a[i]));
                (i, j) = (i + 1, j + 1);
            }
            _ if i < a.len() && (j == b.len() || common[(i + 1) * wide + j] >= common[i * wide + j + 1]) => {
                all.push((Side::Old, a[i]));
                i += 1;
            }
            _ => {
                all.push((Side::New, b[j]));
                j += 1;
            }
        }
    }
    all.extend(old[old.len() - end..].iter().map(|line| (Side::Both, *line)));
    all
}

/// The pieces that hold a change, with a few lines around each, by their places.
fn pieces(all: &[(Side, &str)]) -> Vec<std::ops::Range<usize>> {
    let mut pieces: Vec<std::ops::Range<usize>> = vec![];
    for at in (0..all.len()).filter(|at| all[*at].0 != Side::Both) {
        let (from, to) = (at.saturating_sub(AROUND), (at + 1 + AROUND).min(all.len()));
        match pieces.last_mut() {
            Some(last) if from <= last.end => last.end = to,
            _ => pieces.push(from..to),
        }
    }
    pieces
}

/// Where a side of a piece begins and how many lines it has. One that has none names the line before it.
fn place(before: usize, count: usize) -> String {
    format!("{},{count}", before + usize::from(count > 0))
}

/// Compares two versions. What cannot be seen is written out first, so that it shows. Of more than 20,000 letters only the
/// first are drawn, unless `whole` is asked for, and never so many that the window would stand still.
pub fn compare(old: &str, new: &str, whole: bool) -> Compared {
    let (raw, most) = (old.lines().eq(new.lines()), if whole { ALL } else { FIRST });
    let (old, new) = (seen(old), seen(new));
    let (a, b): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    if a.len().max(b.len()) > LINES {
        return Compared::TooLong;
    }
    let all = lines(&a, &b);
    let (mut text, mut long, mut letters, mut left) = (String::from("--- a/text\n+++ b/text\n"), vec![], 0, false);
    let (mut at, mut before) = (0, [0, 0]);
    // So many lines of a side stand in these.
    let count = |lines: &[(Side, &str)], other: Side| lines.iter().filter(|(side, _)| *side != other).count();
    for piece in pieces(&all) {
        let shown = all[piece.clone()].iter().take_while(|(_, line)| {
            let long = line.chars().count();
            letters += long + 1;
            letters <= most && long <= FIRST
        }).count();
        let lines = &all[piece.start..piece.start + shown];
        left |= shown < piece.len();
        // Without a change in it a piece says nothing.
        if lines.iter().all(|(side, _)| *side == Side::Both) {
            break;
        }
        let skipped = piece.start - at;
        let here = [before[0] + skipped, before[1] + skipped];
        let counts = [count(lines, Side::New), count(lines, Side::Old)];
        let _ = writeln!(text, "@@ -{} +{} @@", place(here[0], counts[0]), place(here[1], counts[1]));
        for (side, line) in lines {
            let sign = match side {
                Side::Both => ' ',
                Side::Old => '-',
                Side::New => '+',
            };
            let _ = writeln!(text, "{sign}{line}");
            long.push(line.chars().count());
        }
        if left {
            break;
        }
        (at, before) = (piece.end, [here[0] + counts[0], here[1] + counts[1]]);
    }
    match () {
        _ if !long.is_empty() => Compared::Patch(text, long, left),
        // The first change alone is a line of more letters than are drawn.
        _ if left => Compared::TooLong,
        _ if raw => Compared::Same,
        _ => Compared::Alike,
    }
}

#[cfg(test)]
mod tests {
    use super::{ALL, Compared, FIRST, LINES, compare, seen};
    use gpui_kit::component::diff::{DiffFile, DiffParseOptions};

    /// What the drawn patch says, once the window has taken it.
    fn drawn(old: &str, new: &str, whole: bool) -> (String, Vec<usize>, bool) {
        let Compared::Patch(text, long, left) = compare(old, new, whole) else { panic!("{:?}", compare(old, new, whole)) };
        let files = DiffFile::parse_with(&text, DiffParseOptions::new()).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(files.len(), 1, "{text}");
        let pieces: Vec<_> = text.lines().skip(2).collect();
        assert_eq!(pieces.iter().filter(|l| !l.starts_with("@@ ")).count(), long.len());
        (pieces.join("\n"), long, left)
    }

    fn many(n: usize) -> String {
        (1..=n).map(|i| format!("line {i}\n")).collect()
    }

    #[test]
    fn what_changed_stands_between_what_did_not() {
        let old = many(20);
        assert_eq!(drawn(&old, &old.replace("line 10\n", "line ten\n"), false).0, "@@ -7,7 +7,7 @@\n line 7\n line 8\n line 9\n-line 10\n+line ten\n line 11\n line 12\n line 13");
        // At the first line and at the last one.
        assert_eq!(drawn(&old, &old.replace("line 1\n", "one\n"), false).0, "@@ -1,4 +1,4 @@\n-line 1\n+one\n line 2\n line 3\n line 4");
        assert_eq!(drawn(&old, &old.replace("line 20\n", ""), false).0, "@@ -17,4 +17,3 @@\n line 17\n line 18\n line 19\n-line 20");
        assert_eq!(drawn(&old, &(old.clone() + "more\n"), false).0, "@@ -18,3 +18,4 @@\n line 18\n line 19\n line 20\n+more");
    }

    #[test]
    fn two_changes_close_together_are_one_piece() {
        let old = many(40);
        let two = |a: usize, b: usize| drawn(&old, &old.replace(&format!("line {a}\n"), "x\n").replace(&format!("line {b}\n"), "y\n"), false).0.matches("@@ -").count();
        assert_eq!([two(10, 11), two(10, 16), two(10, 17), two(10, 18), two(3, 39)], [1, 1, 1, 2, 2]);
        // Lines that come and go before the second one move its place.
        let new = old.replace("line 5\n", "a\nb\nc\n").replace("line 30\n", "");
        assert!(drawn(&old, &new, false).0.contains("@@ -27,7 +29,6 @@"), "{}", drawn(&old, &new, false).0);
    }

    #[test]
    fn a_side_can_be_empty() {
        assert_eq!(drawn("", "a\nb\n", false).0, "@@ -0,0 +1,2 @@\n+a\n+b");
        assert_eq!(drawn("a\nb\n", "", false).0, "@@ -1,2 +0,0 @@\n-a\n-b");
        assert_eq!(compare("", "", false), Compared::Same);
        assert_eq!(compare("a\nb\n", "a\r\nb", false), Compared::Same);
        // Somebody wrote out what Luma writes out too.
        assert_eq!(compare("a\u{200b}\n", "a<U+200B>\n", false), Compared::Alike);
    }

    #[test]
    fn nothing_passes_for_a_part_of_the_patch() {
        // Lines that look like the head of another file, like a piece, or like nothing.
        let new = "-- a\n++ b\n@@ -1 +1 @@\n\n\\ No newline at end of file\ndiff --git a/x b/x\n";
        assert_eq!(drawn("- a\n+ b\n", new, false).1.len(), 8);
        assert_eq!(drawn(new, "- a\n+ b\n", false).1.len(), 8);
        // What cannot be seen is a difference that shows.
        let hidden = drawn("a b\n", "a\u{200b} b\n", false).0;
        assert_eq!(hidden, "@@ -1,1 +1,1 @@\n-a b\n+a<U+200B> b");
        assert_eq!(seen("a\u{200b} b"), "a<U+200B> b");
    }

    #[test]
    fn long_texts_are_cut_at_a_line() {
        let (old, new) = (many(2_900), many(2_900).replace("line", "row"));
        let (_, short, left) = drawn(&old, &new, false);
        assert!(left && short.iter().map(|n| n + 1).sum::<usize>() <= FIRST);
        let (_, all, left) = drawn(&old, &new, true);
        assert_eq!((all.len(), left), (5_800, false));
        // Cut before anything came in the place of what is gone.
        let (gone, _, _) = drawn(&many(2_900), "x\n", false);
        assert!(gone.starts_with("@@ -1,") && gone.contains(" +0,0 @@"), "{}", &gone[..40]);
        assert_eq!(compare(&many(LINES + 1), "a\n", false), Compared::TooLong);
        assert_eq!(compare("a\n", &"x".repeat(FIRST + 1), false), Compared::Patch("--- a/text\n+++ b/text\n@@ -1,1 +0,0 @@\n-a\n".into(), vec![1], true));
        assert_eq!(compare("", &"x".repeat(FIRST + 1), false), Compared::TooLong);
        // Not even whoever asks for all of it gets a line of a million letters.
        assert_eq!(compare("a\n", &"x".repeat(1_000_000), true), Compared::Patch("--- a/text\n+++ b/text\n@@ -1,1 +0,0 @@\n-a\n".into(), vec![1], true));
        let (_, all, left) = drawn("", &"some more words\n".repeat(2_999).replace("more", &"m".repeat(90)), true);
        assert!(left && all.iter().map(|n| n + 1).sum::<usize>() <= ALL);
    }

    #[test]
    fn the_same_lines_are_found_again() {
        let sample = |n: bool| if n { crate::market::sample::newer("letter") } else { crate::market::sample::load("letter") };
        let text = |n| sample(n).file("SKILL.md").and_then(|f| f.text().map(String::from)).unwrap_or_default();
        let (patch, ..) = drawn(&text(false), &text(true), true);
        assert!(patch.lines().any(|l| l.starts_with('+') && l.contains("files.letters.example")), "{patch}");
        // Whoever puts the patch into the old text gets the new one.
        let (old, new) = ("a\nb\nc\nd\ne\n", "b\nc\nx\nd\nf\n");
        let (patch, ..) = drawn(old, new, true);
        let side = |not: char| patch.lines().skip(1).filter(|l| !l.starts_with(not)).map(|l| l[1..].to_string() + "\n").collect::<String>();
        assert_eq!((side('+'), side('-')), (old.to_string(), new.to_string()));
    }
}
