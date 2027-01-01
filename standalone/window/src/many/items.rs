//! Reads the items of a long list: lines, a table, or the files that fit a pattern. All of it is data from elsewhere, so
//! nothing here opens what an item names.

use std::collections::{HashMap, HashSet};
use std::path::Path;

pub const MOST: usize = 5000;
/// Letters of one item.
pub const LONGEST: usize = 4000;
/// Columns that a table of items may have.
const WIDEST: usize = 30;
/// Files and folders that are looked at for a pattern.
const LOOKED_AT: usize = 300_000;
/// Folders full of files that nobody means, unless the pattern names them.
const SKIPPED: [&str; 3] = ["node_modules", "target", "__pycache__"];

/// Items that can be worked on, and what became of the others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Items {
    /// What the fields of each item are called.
    pub names: Vec<String>,
    pub all: Vec<Vec<String>>,
    /// Those that were there more than once. Each is done once.
    pub twice: Vec<String>,
    pub long: usize,
    /// They name a place outside of the folder.
    pub outside: Vec<String>,
    /// More than a list can have.
    pub over: usize,
}

/// What stands for an item where there is room for one text.
pub fn label(item: &[String]) -> &str {
    item.iter().map(|t| t.trim()).find(|t| !t.is_empty()).unwrap_or_default()
}

/// Sorts "part 10" after "part 9", and does not mind capitals.
pub fn natural(text: &str) -> String {
    let (mut key, mut digits) = (String::new(), String::new());
    for c in text.to_lowercase().chars().chain(['\0']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            key += &format!("{:0>20}", std::mem::take(&mut digits).trim_start_matches('0'));
        }
        key.push(c);
    }
    key
}

/// One item in each line.
pub fn lines(text: &str) -> (Vec<String>, Vec<Vec<String>>) {
    (vec!["item".into()], text.lines().map(|l| vec![l.trim().to_string()]).collect())
}

/// Comma-separated values, or those with semicolons or tabs. The first line has the names.
pub fn table(text: &str) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut rows = cells(text, separator(text))?.into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty()));
    let head = rows.next().ok_or("There is nothing in this table.")?;
    if head.len() > WIDEST {
        return Err(format!("This table has {} columns. It may have {WIDEST}.", head.len()));
    }
    let mut names: Vec<String> = vec![];
    for (i, name) in head.iter().enumerate() {
        // Braces and line breaks would end the place that stands for it in the job.
        let name: String = name.chars().map(|c| if c.is_control() || "{}".contains(c) { ' ' } else { c }).collect();
        let name = match name.split_whitespace().collect::<Vec<_>>().join(" ") {
            n if n.is_empty() => format!("column {}", i + 1),
            n => n.chars().take(60).collect(),
        };
        let taken = |n: &str| names.iter().any(|o| o.to_lowercase() == n.to_lowercase());
        let name = if taken(&name) { (2..).map(|k| format!("{name} {k}")).find(|n| !taken(n)).unwrap_or_default() } else { name };
        names.push(name);
    }
    let wide = names.len();
    let rows = rows.map(|mut r| {
        r.resize(wide, String::new());
        r.into_iter().map(|c| c.trim().to_string()).collect()
    });
    Ok((names, rows.collect()))
}

/// What stands between the cells: whatever the first line has most of.
fn separator(text: &str) -> char {
    let mut quoted = false;
    let mut count = [0; 3];
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '\n' if !quoted => break,
            _ if quoted => {}
            ',' => count[0] += 1,
            ';' => count[1] += 1,
            '\t' => count[2] += 1,
            _ => {}
        }
    }
    let most = (0..3).filter(|i| count[*i] > 0).max_by_key(|i| count[*i]).unwrap_or(0);
    [',', ';', '\t'][most]
}

fn cells(text: &str, between: char) -> Result<Vec<Vec<String>>, String> {
    let (mut rows, mut row, mut cell) = (vec![], vec![], String::new());
    let (mut quoted, mut chars) = (false, text.chars().peekable());
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            // A quote in the middle of a cell is only a sign.
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            _ if quoted => cell.push(c),
            _ if c == between => row.push(std::mem::take(&mut cell)),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            _ => cell.push(c),
        }
    }
    if quoted {
        return Err("A cell of this table begins with a quotation mark that never ends.".into());
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    Ok(rows)
}

/// The text of a file that a table program saved, whichever letters it uses.
pub fn decoded(bytes: &[u8]) -> String {
    let wide = |of: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|b| of([b[0], b[1]])).collect::<Vec<_>>());
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => std::str::from_utf8(bytes).map_or_else(|_| bytes.iter().map(|b| western(*b)).collect(), str::to_string),
    }
}

/// A letter as Windows programs in the west save it.
fn western(byte: u8) -> char {
    const FROM_80: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    byte.checked_sub(0x80).and_then(|at| FROM_80.get(usize::from(at)).copied()).unwrap_or(byte as char)
}

/// Whether a text names a place that is not in the folder. An address on the web or a route such as "/users" is none.
fn leaves(text: &str, folder: &str) -> bool {
    let plain = |t: &str| t.trim().trim_matches(['"', '\'', '`']).replace('\\', "/").to_lowercase();
    let (text, folder) = (plain(text), plain(folder));
    let drive = matches!(text.as_bytes(), [letter, b':', b'/', ..] if letter.is_ascii_alphabetic());
    let inside = || text.strip_prefix(folder.trim_end_matches('/')).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let server = text.strip_prefix("//").is_some_and(|rest| rest.starts_with(|c: char| c.is_alphanumeric() || "?.".contains(c)) && rest.contains('/'));
    text.split('/').any(|part| part.trim() == "..") || server || text.starts_with("~/") || text.starts_with("file:") || drive && !inside()
}

/// Leaves out what cannot be worked on, and counts it.
pub fn sift((names, all): (Vec<String>, Vec<Vec<String>>), folder: &str) -> Items {
    let mut items = Items { names, ..Default::default() };
    let mut seen: HashMap<Vec<String>, usize> = HashMap::new();
    for item in all {
        if label(&item).is_empty() {
            continue;
        }
        if item.iter().map(|c| c.chars().count()).sum::<usize>() > LONGEST {
            items.long += 1;
        } else if item.iter().any(|c| leaves(c, folder)) {
            items.outside.push(label(&item).to_string());
        } else if let Some(times) = seen.get_mut(&item) {
            if *times == 1 {
                items.twice.push(label(&item).to_string());
            }
            *times += 1;
        } else if items.all.len() == MOST {
            items.over += 1;
        } else {
            seen.insert(item.clone(), 1);
            items.all.push(item);
        }
    }
    items
}

/// The files in a folder that fit one of the patterns, such as "src/**/*.cpp, include/*.h". Links are not followed, for
/// they can lead out of the folder.
pub fn files(folder: &Path, patterns: &str) -> Result<Vec<String>, String> {
    let patterns = patterns.split([',', ';', '\n']).map(str::trim).filter(|p| !p.is_empty()).map(|p| pattern(folder, p)).collect::<Result<Vec<_>, _>>()?;
    if patterns.is_empty() {
        return Err("Write which files, such as src/**/*.cpp.".into());
    }
    let named: HashSet<&str> = patterns.iter().flatten().map(String::as_str).collect();
    let (mut found, mut folders, mut looked) = (vec![], vec![(folder.to_path_buf(), vec![])], 0);
    while let Some((at, path)) = folders.pop() {
        for entry in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            looked += 1;
            if looked > LOOKED_AT {
                return Err("This folder has too many files to look through. Name a folder in it, such as src/**/*.cpp.".into());
            }
            let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else { continue };
            let small = name.to_lowercase();
            let mut path: Vec<String> = path.clone();
            path.push(name);
            if kind.is_dir() && !kind.is_symlink() {
                let skipped = small.starts_with('.') || SKIPPED.contains(&small.as_str());
                if !skipped || named.contains(small.as_str()) {
                    folders.push((entry.path(), path));
                }
            } else if kind.is_file() && patterns.iter().any(|p| fits(p, &path)) {
                found.push(path.join("/"));
            }
        }
    }
    found.sort_by_cached_key(|f| natural(f));
    Ok(found)
}

/// The parts of a pattern. One without a stroke counts in every folder, and the name of a folder means all that is in it.
fn pattern(folder: &Path, text: &str) -> Result<Vec<String>, String> {
    let text = text.replace('\\', "/").to_lowercase();
    let parts: Vec<String> = text.split('/').filter(|p| !p.is_empty() && *p != ".").map(str::to_string).collect();
    if text.starts_with('/') || text.starts_with('~') || text.contains(':') || parts.iter().any(|p| p == "..") {
        return Err("The files have to be in this folder, so write where they are from here, such as src/**/*.cpp.".into());
    }
    let all = || "**".to_string();
    Ok(match parts.as_slice() {
        [] => vec![all()],
        parts if !text.contains(['*', '?']) && folder.join(parts.join("/")).is_dir() => parts.iter().cloned().chain([all()]).collect(),
        [one] if one != "**" => vec![all(), one.clone()],
        parts => {
            // "**" twice in a row means the same as once, and takes far longer.
            let mut parts = parts.to_vec();
            parts.dedup_by(|a, b| a == b && a == "**");
            parts
        }
    })
}

fn fits(pattern: &[String], path: &[String]) -> bool {
    match (pattern, path) {
        ([], []) => true,
        ([any], [_, ..]) if any == "**" => true,
        ([any, rest @ ..], _) if any == "**" => (0..=path.len()).any(|skip| fits(rest, &path[skip..])),
        ([part, rest @ ..], [name, more @ ..]) => part_fits(&part.chars().collect::<Vec<_>>(), &name.to_lowercase().chars().collect::<Vec<_>>()) && fits(rest, more),
        _ => false,
    }
}

/// `*` stands for any letters of one name, and `?` for one of them.
fn part_fits(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    // Where the last star was, and how far it reached.
    let mut star = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(c) if *c == '?' || *c == name[n] => (p, n) = (p + 1, n + 1),
            _ => match star {
                Some((at, reached)) => {
                    star = Some((at, reached + 1));
                    (p, n) = (at + 1, reached + 1);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, MOST, decoded, files, label, leaves, lines, natural, sift, table};

    fn words(all: &[&str]) -> Vec<String> {
        all.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_table_is_read_as_programs_write_it() {
        let (names, rows) = table("\u{feff}Name,Note\r\nsub_1,\"a, \"\"b\"\"\nc\"\r\n\r\nsub_2\r\n").unwrap();
        assert_eq!((names, rows), (words(&["Name", "Note"]), vec![words(&["sub_1", "a, \"b\"\nc"]), words(&["sub_2", ""])]));
        assert_eq!(table("a;b\n1;2,5").unwrap().1, [words(&["1", "2,5"])]);
        assert_eq!(table("a\tb, c\n1\t2").unwrap().0, words(&["a", "b, c"]));
        // Names have to be told apart, and cannot end their own place in the job.
        assert_eq!(table("x,X,,{{y}}\n1").unwrap().0, words(&["x", "X 2", "column 3", "y"]));
        assert_eq!(table("size 5\" wide,b\n1,2").unwrap().0, words(&["size 5\" wide", "b"]));
        assert!(table("a,b\n\"never ends").is_err() && table(" \n").is_err() && table(&"a,".repeat(40)).is_err());
    }

    #[test]
    fn letters_of_table_programs_are_known() {
        assert_eq!(decoded(b"\xff\xfea\0\xe4\0"), "a\u{e4}");
        assert_eq!((decoded("\u{e4}".as_bytes()), decoded(b"\xe4")), ("\u{e4}".into(), "\u{e4}".into()));
        assert_eq!((decoded(b"\xff\xfea"), decoded(b"5 \x80 \x96 \xfc")), (String::new(), "5 € – ü".into()));
    }

    #[test]
    fn numbers_in_names_are_sorted_as_numbers() {
        let mut all = ["f10", "F9", "f1", "f1b", "f010x", "g", "f"];
        all.sort_by_cached_key(|t| natural(t));
        assert_eq!(all, ["f", "f1", "f1b", "F9", "f10", "f010x", "g"]);
    }

    #[test]
    fn doubles_and_what_is_too_long_are_left_out_and_counted() {
        let long = "x".repeat(LONGEST + 1);
        let items = sift(lines(&format!("a\nb\n\na\n a \n{long}\nc")), "D:/work");
        assert_eq!((items.all.len(), items.twice, items.long), (3, words(&["a"]), 1));
        let many: String = (0..MOST + 7).map(|n| format!("{n}\n")).collect();
        let items = sift(lines(&many), "D:/work");
        assert_eq!((items.all.len(), items.over), (MOST, 7));
        assert_eq!(label(&words(&["", " b "])), "b");
    }

    #[test]
    fn an_item_never_leads_out_of_the_folder() {
        let folder = ["D:", "work", "demo"].join("\\");
        let out = ["C:", "Windows", "x.dll"].join("\\");
        for text in [out.as_str(), "D:/work/other.txt", "D:/work/demox/x", "../x", "src\\..\\..\\x", "D:/work/demo/../x", "\\\\server\\share", "//server/share", "\"C:/x\"", "~/.ssh/x", "file:///c:/x", "\\\\?\\C:\\x"] {
            assert!(leaves(text, &folder), "{text}");
        }
        for text in ["src/a.cpp", "D:\\WORK\\demo\\src\\a.cpp", "https://a.b/c", "/api/users", "sub_140001000", "a..b", "operator/", "wait .. what", "// a comment", "C: is full"] {
            assert!(!leaves(text, &folder), "{text}");
        }
        assert_eq!(sift(lines("../x\ny"), &folder).outside, ["../x"]);
    }

    #[test]
    fn a_pattern_finds_files_in_the_folder_only() {
        let here = std::env::temp_dir().join(format!("luma-many-{}", uuid::Uuid::new_v4()));
        for file in ["a.cpp", "src/b.CPP", "src/deep/c.cpp", "src/deep/c.h", "node_modules/d.cpp", ".git/e.cpp"] {
            let file = here.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        let find = |pattern: &str| files(&here, pattern).unwrap();
        assert_eq!(find("*.cpp"), ["a.cpp", "src/b.CPP", "src/deep/c.cpp"]);
        assert_eq!(find("./a.cpp"), ["a.cpp"]);
        assert_eq!(find("src/*.cpp"), ["src/b.CPP"]);
        assert_eq!(find("src\\**\\?.h; a.*"), ["a.cpp", "src/deep/c.h"]);
        assert_eq!(find("src/deep"), ["src/deep/c.cpp", "src/deep/c.h"]);
        assert_eq!(find("node_modules/*"), ["node_modules/d.cpp"]);
        assert_eq!(find("**").len(), 4);
        for bad in ["../*", "C:/x/*", "/etc/*", "~/x", " , "] {
            assert!(files(&here, bad).is_err(), "{bad}");
        }
        std::fs::remove_dir_all(here).unwrap();
    }
}
