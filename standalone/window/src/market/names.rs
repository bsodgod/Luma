//! File names, and what a file is. Both are judged by the letters alone, before anything lies on the disk.

use super::plain::{hidden_in, seen};
use super::{Entry, Stuff, Trouble};
use std::collections::HashSet;

/// How the files end that somebody can run. `lines.rs` has the same ones for its words.
const PROGRAMS: [&str; 26] = ["bash", "bat", "cjs", "cmd", "cs", "exe", "go", "java", "js", "jsx", "kt", "lua", "mjs", "php", "pl", "ps1", "psm1", "py", "pyw", "rb", "rs", "sh", "ts", "tsx", "vbs", "zsh"];
/// Others that Windows, a shell or a browser runs. The page counts them as files.
const SCRIPTS: [&str; 43] = [
    "ahk", "applescript", "appref-ms", "au3", "awk", "cmake", "command", "csh", "csproj", "desktop", "fish", "gadget", "gradle", "hta", "inf", "ipynb", "iqy", "jl", "job", "jse", "ksh", "library-ms", "mk", "nu", "ps1xml", "psd1", "pth", "r", "reg", "scf", "scpt", "sct",
    "search-ms", "settingcontent-ms", "slk", "swift", "tcl", "url", "vb", "vbe", "wsc", "wsf", "wsh",
];
const PICTURES: [&str; 5] = ["gif", "jpeg", "jpg", "png", "webp"];
/// Texts that a model reads and that no program runs. What is not here stays packed.
const TEXTS: [&str; 24] = ["md", "mdx", "markdown", "txt", "rst", "csv", "tsv", "json", "jsonl", "yaml", "yml", "toml", "xml", "xsd", "xsl", "dtd", "html", "htm", "css", "tex", "excalidraw", "drawio", "license", "licence"];
/// Texts without an ending.
const PLAIN: [&str; 5] = ["license", "licence", "copying", "readme", "notice"];
/// They end as texts do, but a program does what they say.
const ORDERS: [&str; 2] = ["package.json", "pyproject.toml"];
/// No text is longer than this.
pub const LONGEST: usize = 1024 * 1024;
/// So long can a path be and still have room under Luma's own folder.
const PATH: usize = 180;
/// Names that Windows keeps for its devices. COM and LPT with a figure are looked at by themselves.
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];

/// The last part of a path.
pub fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// How a name ends, in small letters: "py". Nothing for a name without a dot.
pub fn end(path: &str) -> String {
    last(path).rsplit_once('.').map_or(String::new(), |(_, end)| end.to_lowercase())
}

/// Whether the last part of a path is this name, in any mix of big and small letters.
pub fn is(path: &str, name: &str) -> bool {
    last(path).eq_ignore_ascii_case(name)
}

/// Whether a text names the folder of this file and nothing in it: "in `scripts/`", "the scripts folder".
pub fn folder_said(text: &str, path: &str) -> bool {
    let inside = |c: char| c.is_alphanumeric() || "_-*{<$".contains(c);
    let Some(folder) = path.rsplit_once('/').map(|(over, _)| last(over)).filter(|folder| !folder.is_empty()) else { return false };
    ["/", "\\", " folder", " directory", "` folder", "` directory"].iter().any(|end| {
        let word = format!("{folder}{end}");
        text.match_indices(&word).any(|(at, _)| !text[..at].ends_with(|c| inside(c) || c == '.') && !text[at + word.len()..].starts_with(inside))
    })
}

/// Whether somebody can run it, by its ending.
pub fn runs(path: &str) -> bool {
    PROGRAMS.contains(&end(path).as_str())
}

/// Whether it is a program by its ending, or by a first line that names what runs it.
pub fn program(path: &str, bytes: &[u8]) -> bool {
    runs(path) || SCRIPTS.contains(&end(path).as_str()) || bytes.starts_with(b"#!")
}

/// Whether it ends as a text or a picture does.
pub fn calls_itself(path: &str) -> Option<&'static str> {
    let end = end(path);
    let picture = end == "svg" || PICTURES.contains(&end.as_str());
    if picture { Some("picture") } else { TEXTS.contains(&end.as_str()).then_some("text") }
}

/// Whether a model reads it as it is, by its name alone.
pub fn reads(path: &str) -> bool {
    calls_itself(path).is_some() || PLAIN.iter().any(|name| is(path, name))
}

/// Whether it is a picture up to its last byte. Nobody sees what hangs on one, and Python runs an archive that does.
fn picture(bytes: &[u8]) -> bool {
    let whole = match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', parts @ ..] => png(parts),
        [0xff, 0xd8, 0xff, ..] => bytes.ends_with(b"\xff\xd9"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', parts @ ..] => gif(parts),
        [b'R', b'I', b'F', b'F', a, b, c, d, b'W', b'E', b'B', b'P', ..] => (bytes.len() - 8).saturating_sub(u32::from_le_bytes([*a, *b, *c, *d]) as usize) < 2,
        _ => false,
    };
    // An archive is read from its end, where up to 64 KB of anything can follow.
    whole && !bytes[bytes.len().saturating_sub(66_000)..].windows(4).any(|four| four == b"PK\x05\x06")
}

/// Whether the parts of a PNG, each with its length before it, end where the file does.
fn png(mut parts: &[u8]) -> bool {
    while let [a, b, c, d, kind @ ..] = parts {
        let long = u32::from_be_bytes([*a, *b, *c, *d]) as usize;
        let Some(rest) = kind.get(long.saturating_add(8)..) else { return false };
        if kind.starts_with(b"IEND") {
            return rest.is_empty();
        }
        parts = rest;
    }
    false
}

/// The same for a GIF. Behind the size of the picture come its colours, and then blocks that each have a mark.
fn gif(parts: &[u8]) -> bool {
    let colours = |flags: u8| if flags & 0x80 == 0 { 0 } else { 3 << ((flags & 7) + 1) };
    let [_, _, _, _, flags, _, _, rest @ ..] = parts else { return false };
    let Some(mut rest) = rest.get(colours(*flags)..) else { return false };
    loop {
        let head = match rest {
            [b';'] => return true,
            [0x21, _, ..] => 2,
            [0x2c, about @ ..] if about.len() > 9 => 11 + colours(about[8]),
            _ => return false,
        };
        // Pieces, each with its length before it, up to one without any.
        let mut at = head;
        loop {
            match rest.get(at) {
                None => return false,
                Some(0) => break,
                Some(long) => at += 1 + usize::from(*long),
            }
        }
        rest = &rest[at + 1..];
    }
}

/// Whether a text is an SVG, and not only called one.
fn drawing(text: &str) -> bool {
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    // What an XML file begins with, and comments.
    while let Some((mark, end)) = [("<?", "?>"), ("<!--", "-->"), ("<!", ">")].into_iter().find(|(mark, _)| rest.starts_with(mark)) {
        let Some((_, after)) = rest[mark.len()..].split_once(end) else { return false };
        rest = after.trim_start();
    }
    rest.starts_with("<svg") && rest.trim_end().ends_with('>')
}

/// The letters of a file, if they are nothing but letters.
pub fn letters(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes).ok().filter(|text| !text.contains('\0'))
}

/// What a file is for a chat. Without bytes it goes by the name alone, for whoever asks before it is loaded. In doubt it
/// is `Other`, which stays packed.
pub fn stuff(path: &str, bytes: &[u8]) -> Stuff {
    let (name, end) = (last(path).to_lowercase(), end(path));
    let known = if name.contains('.') { TEXTS.contains(&end.as_str()) } else { PLAIN.contains(&name.as_str()) };
    match end.as_str() {
        "svg" if bytes.is_empty() || letters(bytes).is_some_and(drawing) => Stuff::Picture,
        end if PICTURES.contains(&end) && (bytes.is_empty() || picture(bytes)) => Stuff::Picture,
        _ if known && !ORDERS.contains(&name.as_str()) && bytes.len() <= LONGEST && !bytes.starts_with(b"#!") && letters(bytes).is_some() => Stuff::Text,
        _ => Stuff::Other,
    }
}

/// Whether Windows can have a file or folder of this name, and whether it would get just this one.
fn fits(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim().to_lowercase();
    let port = |stem: &str| ["com", "lpt"].iter().filter_map(|port| stem.strip_prefix(port)).any(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)));
    // The short name that Windows gives to another file: GIT~1, PROGRA~1.TXT.
    let (base, end) = part.rsplit_once('.').unwrap_or((part, ""));
    let short = base.split_once('~').is_some_and(|(first, n)| !first.is_empty() && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) && base.chars().count() <= 8 && end.chars().count() <= 3;
    !part.is_empty()
        && part != ".."
        && !part.ends_with(['.', ' '])
        && !part.chars().any(|c| "<>:\"\\|?*\u{feff}".contains(c) || c.is_control())
        && !hidden_in(part)
        && !DEVICES.contains(&stem.as_str())
        && !port(&stem)
        && !short
        && !part.eq_ignore_ascii_case(".git")
        && part.encode_utf16().count() <= 255
}

/// Windows takes two names for one if only the size of their letters differs. It looks at each letter by itself.
fn same(path: &str) -> String {
    let big = |c: char| {
        let mut all = c.to_uppercase();
        all.next().filter(|_| all.next().is_none()).unwrap_or(c)
    };
    path.chars().map(big).collect()
}

/// Why an entry cannot be there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Link,
    Name,
    /// Windows takes its name for that of another one.
    Twice,
}

/// The first entry that cannot be there.
fn wrong(entries: &[Entry]) -> Option<(&Entry, Wrong)> {
    let (mut files, mut folders) = (HashSet::new(), HashSet::new());
    entries.iter().find_map(|entry| {
        if ["120000", "160000"].contains(&entry.mode.as_str()) {
            return Some((entry, Wrong::Link));
        }
        if entry.path.len() > PATH && entry.path.chars().count() > PATH {
            return Some((entry, Wrong::Name));
        }
        let name = same(&entry.path);
        let mut above: Vec<_> = name.match_indices('/').map(|(at, _)| name[..at].to_string()).collect();
        if entry.mode == "040000" {
            above.push(name.clone());
        }
        let twice = above.iter().any(|folder| files.contains(folder)) || folders.contains(&name) && entry.mode != "040000";
        let twice = twice || entry.mode != "040000" && !files.insert(name);
        folders.extend(above);
        match entry.path.split('/').all(fits) {
            false => Some((entry, Wrong::Name)),
            true => twice.then_some((entry, Wrong::Twice)),
        }
    })
}

/// Whether Windows can have all of these files, each under its own name. A thing with one that it cannot have is refused
/// as a whole, because without that file it would not be what was shown.
pub fn refuse(entries: &[Entry]) -> Result<(), Trouble> {
    refused(entries).map_or(Ok(()), |(_, why)| Err(why))
}

/// Whether these are one name for Windows, or one of them would have to be a file and a folder.
fn clash(one: &str, other: &str) -> bool {
    let (one, other) = (same(one) + "/", same(other) + "/");
    one.starts_with(&other) || other.starts_with(&one)
}

/// The same with the file because of which.
pub fn refused(entries: &[Entry]) -> Option<(&Entry, Trouble)> {
    let (entry, why) = wrong(entries)?;
    let path = seen(&entry.path);
    let first = || entries.iter().find(|other| other.mode != "040000" && other.path != entry.path && clash(&other.path, &entry.path));
    Some((entry, match why {
        Wrong::Link => Trouble::Link(path),
        Wrong::Name => Trouble::Name(path),
        Wrong::Twice => first().map_or(Trouble::Name(path.clone()), |other| Trouble::Twice(seen(&other.path), path)),
    }))
}

#[cfg(test)]
mod tests {
    use super::{PROGRAMS, SCRIPTS, TEXTS, is, program, refuse, runs, stuff};
    use crate::market::{Entry, Load, Look, Stuff, Trouble, lines};

    fn entries(paths: &[&str]) -> Vec<Entry> {
        paths.iter().map(|path| Entry { path: path.to_string(), mode: "100644".into(), ..Default::default() }).collect()
    }

    #[test]
    fn what_windows_cannot_have_is_refused() {
        let long = "x".repeat(256);
        let deep = "folder/".repeat(26) + "a.md";
        let bad = [
            "", "a//b.md", "/a.md", "a/", ".", "./a.md", "../x", "a/../b.md", "a.", "a. /b.md", "x ", "SKILL.md.", "a:b", "a.txt::$DATA", "C:/x", "a\\b", "a<b", "a>b", "a\"b", "a|b", "q?.md", "*.md", "a\nb", "a\u{7f}b",
            "a\u{202e}b", "a\u{200b}b", "\u{feff}a.md", "in\u{ad}voice.md", "\u{645}\u{200c}\u{645}.md", "\u{915}\u{200d}\u{937}.md", "CON.md", "con", "Prn.tar.gz", "aux .md", "nul", "conin$", "CONOUT$.txt", "com0", "COM1.txt", "lpt9.a.b", "COM¹.txt", "lpt³", "GIT~1", "progra~1/a.md", "MICROS~2.TXT", ".git", "a/.GIT/config", &long, &deep,
        ];
        for path in bad {
            assert!(matches!(refuse(&entries(&["SKILL.md", path])), Err(Trouble::Name(_))), "{path:?}");
        }
        let fine = ["SKILL.md", "a/b c/d.md", ".mcp.json", ".gitignore", "com.md", "com10.md", "console.md", "lpt.txt", "null.md", "Übersicht é.md", "e\u{301}.md", "漢字.md", "a~b.md", "notes~final.md", "a..b.md", "\u{26a0}\u{fe0f}.md", "contents~12345.md"];
        assert_eq!(refuse(&entries(&fine)), Ok(()));
        assert_eq!(refuse(&[]), Ok(()));
    }

    #[test]
    fn the_first_bad_one_is_named() {
        assert_eq!(refuse(&entries(&["a.md", "b/CON.md", "c."])), Err(Trouble::Name("b/CON.md".into())));
        assert_eq!(refuse(&entries(&["A.md", "b.md", "a.md"])), Err(Trouble::Twice("A.md".into(), "a.md".into())));
        assert_eq!(refuse(&entries(&["ÄRGER.md", "ärger.md"])), Err(Trouble::Twice("ÄRGER.md".into(), "ärger.md".into())));
        // A file that is a folder too, whichever comes first.
        assert_eq!(refuse(&entries(&["a", "a/b"])), Err(Trouble::Twice("a".into(), "a/b".into())));
        assert_eq!(refuse(&entries(&["x/a/b", "X/A"])), Err(Trouble::Twice("x/a/b".into(), "X/A".into())));
        // What nobody sees is written out.
        assert_eq!(refuse(&entries(&["a\u{202e}dm.exe"])), Err(Trouble::Name("a<U+202E>dm.exe".into())));
        // Folders of the same name in other letters become one, and nothing gets lost by that. One letter in two spellings is
        // two names for Windows.
        assert_eq!(refuse(&entries(&["Docs/a.md", "docs/b.md", "é.md", "e\u{301}.md"])), Ok(()));
        for mode in ["120000", "160000"] {
            let link = Entry { path: "here.md".into(), mode: mode.into(), ..Default::default() };
            assert_eq!(refuse(&[link]), Err(Trouble::Link("here.md".into())));
        }
        let folder = Entry { path: "docs".into(), mode: "040000".into(), ..Default::default() };
        assert_eq!(refuse(&[folder, entries(&["docs/a.md"]).remove(0)]), Ok(()));
    }

    #[test]
    fn a_file_is_what_it_says_and_what_is_in_it() {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x01tIMEa\0\0\0\0\0\0\0\0IEND\xaeB`\x82";
        let all: [(&str, &[u8], Stuff); 24] = [
            ("SKILL.md", b"# A", Stuff::Text), ("a/skill.MD", "é".as_bytes(), Stuff::Text), ("LICENSE", b"MIT", Stuff::Text), ("Readme", b"a", Stuff::Text), ("a.json", b"{}", Stuff::Text), ("a.html", b"<p>", Stuff::Text), ("notes.md", b"MZ\x90\0", Stuff::Other), ("notes.md", b"\xff\xfeA\0", Stuff::Other),
            ("look.png", PNG, Stuff::Picture), ("look.png", b"\xff\xd8\xff\xe0\xff\xd9", Stuff::Picture), ("look.webp", b"RIFF\x08\0\0\0WEBPVP8 ", Stuff::Picture), ("look.png", b"MZ\x90\0", Stuff::Other), ("a.svg", b"<svg/>", Stuff::Picture), ("a.svg", b"\xff\xfe", Stuff::Other),
            ("run.py", b"print()", Stuff::Other), ("package.json", b"{}", Stuff::Other), ("a/PyProject.toml", b"", Stuff::Other), ("Makefile", b"all:", Stuff::Other), ("Dockerfile", b"FROM", Stuff::Other), (".npmrc", b"a", Stuff::Other), (".env", b"a", Stuff::Other), (".gitignore", b"a", Stuff::Other), ("form.docx", b"PK", Stuff::Other), ("font.ttf", b"", Stuff::Other),
        ];
        for (path, bytes, want) in all {
            assert_eq!(stuff(path, bytes), want, "{path}");
        }
        // Its first line names what runs it.
        assert_eq!(stuff("steps.txt", b"#!/bin/sh\necho one"), Stuff::Other);
        // Before it is loaded only the name can say something.
        for (path, want) in [("a.md", Stuff::Text), ("a.png", Stuff::Picture), ("a.svg", Stuff::Picture), ("LICENSE", Stuff::Text), ("a.py", Stuff::Other), ("", Stuff::Other)] {
            assert_eq!(stuff(path, &[]), want, "{path}");
        }
        assert_eq!((stuff("a.txt", &vec![b'a'; super::LONGEST]), stuff("a.txt", &vec![b'a'; super::LONGEST + 1])), (Stuff::Text, Stuff::Other));
        assert!(is("a/skill.MD", "SKILL.md") && !is("a/SKILL.md.txt", "SKILL.md"));
    }

    #[test]
    fn a_picture_is_one_from_its_first_byte_to_its_last() {
        let png = [&b"\x89PNG\r\n\x1a\n"[..], b"\0\0\0\x03tEXtabc\0\0\0\0", b"\0\0\0\0IEND\xaeB`\x82"].concat();
        let archive = b"PK\x05\x06\0\0";
        let gif = [&b"GIF89a\x01\0\x01\0\x80\0\0"[..], &[0; 6], b"\x21\xf9\x04\0\0\0\0\0", b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;"].concat();
        for (path, bytes) in [("a.png", png.clone()), ("a.jpg", b"\xff\xd8\xff\xe0ab\xff\xd9".to_vec()), ("a.gif", gif.clone()), ("a.webp", b"RIFF\x08\0\0\0WEBPVP8 ".to_vec())] {
            assert_eq!(stuff(path, &bytes), Stuff::Picture, "{path}");
            for more in [&b"\necho one\n"[..], archive] {
                assert_eq!(stuff(path, &[&bytes[..], more].concat()), Stuff::Other, "{path}");
            }
        }
        // An archive inside of a part, whose end is still near enough to the end of the file.
        let inside = [&png[..8], b"\0\0\0\x04tEXtPK\x05\x06\0\0\0\0", b"\0\0\0\0IEND\xaeB`\x82"].concat();
        for bad in [&inside[..], &png[..png.len() - 1], &png[..8], b"\x89PNG\r\n\x1a\n\xff\xff\xff\xffIEND"] {
            assert_eq!(stuff("a.png", bad), Stuff::Other);
        }
        // The first one is a program too, for whoever runs it.
        for bad in [&b"GIF89a=1;console.log('one');"[..], &gif[..gif.len() - 1], &gif[..13], b"GIF89a", b"GIF89a\0\0;", &[&gif[..gif.len() - 1], b"\x2c;"].concat()] {
            assert_eq!(stuff("a.gif", bad), Stuff::Other);
        }
        for svg in ["<svg></svg>", "\u{feff}<?xml version=\"1.0\"?>\n<!-- a > b -->\n<!DOCTYPE svg PUBLIC \"a\">\n<svg width=\"1\"/>\n"] {
            assert_eq!(stuff("a.svg", svg.as_bytes()), Stuff::Picture, "{svg}");
        }
        for other in ["print('one')", "# <svg></svg>", "<!-- <svg></svg>", "<html></html>", "<svg></svg>\necho one"] {
            assert_eq!(stuff("a.svg", other.as_bytes()), Stuff::Other, "{other}");
        }
    }

    #[test]
    fn a_program_is_known_by_its_ending_or_its_first_line() {
        assert!(program("a.hta", b"") && program("a.REG", b"") && program("a.settingcontent-ms", b"") && program("a.py", b"") && program("bin/install", b"#!/bin/sh\n"));
        assert!(!program("Makefile", b"all:") && !program("a.sql", b"") && !program(".gitignore", b"# !a"));
        assert!(SCRIPTS.iter().all(|end| !PROGRAMS.contains(end) && !TEXTS.contains(end)));
    }

    #[test]
    fn the_page_counts_the_same_programs() {
        let words = |path: &str| lines::facts(&Load::default(), &Look { packed: vec![path.into()], ..Default::default() })[0].1.clone();
        for end in PROGRAMS {
            assert_eq!((words(&format!("a.{end}")).as_str(), runs(&format!("a.{end}"))), ("1 program, packed", true), "{end}");
        }
        for end in TEXTS.iter().chain(&["docx", "zip", "ttf", "so", "swift", "sql"]) {
            assert_eq!((words(&format!("a.{end}")).as_str(), runs(&format!("a.{end}"))), ("1 file, packed", false), "{end}");
        }
    }
}
