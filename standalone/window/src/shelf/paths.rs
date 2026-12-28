//! Files that an answer names: where they stand in its words, whether they are there, and what a click may do with them.
//! An answer is what a model says, and a model may have read anything, so this is strict. Only what surely is a harmless
//! file in the chat's folder opens. Another file on this computer is shown in Explorer, and all else gets no link.

use crate::omp::plain;
use std::collections::HashMap;
use std::ops::Range;
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

/// Links in one answer, and names that are looked up for them.
const MOST: usize = 50;
const LOOKED: usize = 400;
/// What `GetDriveTypeW` says of a disk that is built in.
const FIXED: u32 = 3;
/// What a link leads to that stands for a file: its number among the files of the answer.
const LINK: &str = "luma-file:";

/// Kinds that the usual program only shows. What can run, what may hold something that runs, and what is not known here
/// is not among them.
const OPENS: [&str; 36] = [
    "txt", "md", "markdown", "log", "json", "jsonl", "toml", "yaml", "yml", "csv", "tsv", "pdf", "html", "htm", "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "rs", "c", "h", "cc", "cpp", "hpp",
    "cs", "go", "ts", "tsx", "css", "sql", "diff", "patch", "srt",
];

/// A file that is there.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    /// As the disk has it.
    pub path: PathBuf,
    /// From the chat's folder on, or all of it for one outside.
    pub name: String,
    pub inside: bool,
    /// A click opens it. Otherwise it is shown in Explorer.
    pub opens: bool,
}

/// The kind of a file, by what comes after the last dot of its name.
pub fn kind(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, kind)| kind.to_lowercase()).unwrap_or_default()
}

/// Whether a click opens a file of this kind if it lies in the folder.
pub fn may_open(name: &str) -> bool {
    OPENS.contains(&kind(name).as_str())
}

/// A name that Windows takes for a device, whatever its ending.
fn device(step: &str) -> bool {
    let stem = step.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let port = |of: &str| stem.strip_prefix(of).is_some_and(|n| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"));
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$") || port("COM") || port("LPT")
}

/// A name taken apart: its drive, if it says one, and the steps from there. Nothing for one that means more than it seems to:
/// other computers, devices, second streams of a file, signs that hide something, and all that Windows would read differently.
fn steps(path: &str) -> Option<(Option<char>, Vec<&str>)> {
    let odd = path.len() > 1000 || path != plain(path) || path.contains(['<', '>', '"', '|', '?', '*', '\n', '\t']);
    let slash = |c: char| matches!(c, '/' | '\\');
    let (drive, rest) = match path.split_once(':') {
        Some((drive, rest)) => (Some(drive.chars().next().filter(|c| drive.len() == 1 && c.is_ascii_alphabetic() && rest.starts_with(slash))?), &rest[1..]),
        None => (None, path),
    };
    if odd || rest.contains(':') || rest.starts_with(slash) && (drive.is_none() || rest[1..].starts_with(slash)) {
        return None;
    }
    let steps: Vec<&str> = rest.split(slash).filter(|s| !matches!(*s, "" | ".")).collect();
    let sound = |s: &&str| !s.ends_with(['.', ' ']) && !s.starts_with(' ') && !device(s);
    (!steps.is_empty() && steps.iter().all(sound)).then_some((drive, steps))
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// A disk in this computer, and no share that only has a letter. The answer comes from here, nobody else is asked.
fn built_in(drive: char) -> bool {
    let root: Vec<u16> = Path::new(&format!("{drive}:\\")).as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the name ends with a zero and lives through the call.
    unsafe { GetDriveTypeW(root.as_ptr()) == FIXED }
}

/// Without what Windows puts before a whole path, which other programs do not know.
fn short(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(rest), _) => format!(r"\\{rest}").into(),
        (_, Some(rest)) => rest.into(),
        _ => path.into(),
    }
}

/// The steps from the folder on, if a path taken apart lies in it. The folder may be all of a drive.
fn below<'a, 'b>(folder: &str, drive: Option<char>, all: &'a [&'b str]) -> Option<&'a [&'b str]> {
    // Without a drive it begins at the folder.
    let Some(drive) = drive else { return Some(all) };
    let whole = folder.split_once(':').filter(|(at, rest)| at.len() == 1 && matches!(*rest, "/" | "\\"));
    // A folder on another computer has no letter here, so a path with one is never below it.
    let (at, own) = whole.map_or_else(|| steps(folder), |(at, _)| Some((at.chars().next(), vec![])))?;
    let inside = at.is_some_and(|at| at.eq_ignore_ascii_case(&drive)) && all.len() > own.len() && own.iter().zip(all).all(|(a, b)| same(a, b));
    inside.then(|| &all[own.len()..])
}

/// The file that `path` names in a chat of this folder, if it is one and is there.
pub fn find(folder: &str, path: &str) -> Option<File> {
    let (drive, all) = steps(path)?;
    let below = below(folder, drive, &all);
    let (root, steps) = match (below, drive) {
        (Some(steps), _) => (Path::new(folder).canonicalize().ok()?, steps),
        (None, Some(drive)) if built_in(drive) => (Path::new(&format!("{drive}:\\")).canonicalize().ok()?, &all[..]),
        _ => return None,
    };
    let mut at = root.clone();
    for (i, step) in steps.iter().enumerate() {
        at.push(step);
        // Each step is looked at as it is. A link could lead to another computer, and Windows would offer that one the sign-in.
        let is = at.symlink_metadata().ok()?;
        let last = i + 1 == steps.len();
        if is.file_type().is_symlink() || last && !is.is_file() || !last && !is.is_dir() {
            return None;
        }
    }
    // What the disk calls it has to be what was said, or it is an old short name for something else.
    let real = at.canonicalize().ok()?;
    let own: Vec<_> = real.strip_prefix(&root).ok()?.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    if own.len() != steps.len() || !own.iter().zip(steps).all(|(a, b)| same(a, b)) {
        return None;
    }
    let (path, inside) = (short(&real), below.is_some());
    let name = if inside { own.join("\\") } else { path.display().to_string() };
    Some(File { inside, opens: inside && may_open(&name), path, name })
}

/// The name without the line that stands behind it, as in `main.rs:12:5`, `main.rs:12-20` or `main.rs#L12`.
fn no_line(name: &str) -> &str {
    let line = |n: &str| n.starts_with(|c: char| c.is_ascii_digit()) && n.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '–' | 'L'));
    let name = name.rsplit_once("#L").filter(|(_, n)| line(n)).map_or(name, |(file, _)| file);
    let cut = |name| str::rsplit_once(name, ':').filter(|(file, n)| file.len() > 1 && line(n)).map_or(name, |(file, _)| file);
    cut(cut(name))
}

/// The address of a link as a path: `file:///C:/a%20b.md` is `C:/a b.md`.
fn address(target: &str) -> String {
    let target = target.strip_prefix("file:///").unwrap_or(target);
    let (mut out, mut rest) = (Vec::with_capacity(target.len()), target.as_bytes());
    while let [first, more @ ..] = rest {
        let byte = more.get(..2).filter(|_| *first == b'%').and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        out.push(byte.unwrap_or(*first));
        rest = if byte.is_some() { &more[2..] } else { more };
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Something in an answer that may be the name of a file.
#[derive(Debug, PartialEq)]
struct Spot {
    /// What the link takes the place of, or goes around.
    at: Range<usize>,
    form: Form,
    name: String,
}

#[derive(Debug, PartialEq)]
enum Form {
    Words,
    /// The address of a link that is there.
    Address,
    /// A whole picture, by the words for those who cannot see it.
    Picture(String),
}

/// The parts of an answer that are no block of code and no HTML. In each of them the signs of Markdown stand for themselves.
pub fn prose(text: &str) -> Vec<Range<usize>> {
    let (mut parts, mut at): (Vec<Range<usize>>, _) = (vec![], 0);
    let (mut fence, mut html, mut listed, mut blank) = (None::<(char, usize)>, false, false, true);
    for line in text.split_inclusive('\n') {
        let here = at..at + line.len();
        at = here.end;
        let deep: usize = line.chars().take_while(|c| matches!(c, ' ' | '\t')).map(|c| if c == '\t' { 4 } else { 1 }).sum();
        let bare = line.trim_start_matches([' ', '\t', '>']).trim_end();
        let number = bare.trim_start_matches(|c: char| c.is_ascii_digit());
        let item = bare.strip_prefix(['-', '*', '+']).or(number.strip_prefix(['.', ')']).filter(|_| number.len() < bare.len())).filter(|rest| rest.is_empty() || rest.starts_with(' '));
        let first = item.map_or(bare, str::trim_start);
        let mark = first.chars().next().filter(|c| matches!(c, '`' | '~')).map(|c| (c, first.chars().take_while(|x| *x == c).count())).filter(|(_, n)| *n >= 3);
        if let Some((sign, long)) = fence {
            if mark.is_some_and(|(s, n)| s == sign && n >= long && first.len() == n) {
                fence = None;
            }
            blank = true;
            continue;
        }
        if let Some(open) = mark.filter(|(sign, n)| *sign == '~' || !first[*n..].contains('`')) {
            fence = Some(open);
            continue;
        }
        listed = item.is_some() || listed && (deep > 0 || !blank || bare.is_empty());
        html = !bare.is_empty() && (html || blank && tag(bare).is_some());
        let code = blank && item.is_none() && deep >= if listed { 8 } else { 4 };
        let define = bare.starts_with('[') && bare.contains("]:");
        if !bare.is_empty() && !html && !code && !define {
            match parts.last_mut().filter(|p| p.end == here.start && !blank && item.is_none() && !bare.starts_with(['#', '|'])) {
                Some(part) => part.end = here.end,
                None => parts.push(here),
            }
        }
        // Code that is set in goes on until a line stands further left.
        blank = bare.is_empty() || code;
    }
    parts
}

/// The start of a text, as far as something that begins there can go. Without an end to it a sly text would take for ever.
fn near(text: &str) -> &str {
    &text[..text.floor_char_boundary(4000)]
}

/// So many brackets inside each other, and so many backticks in a row, are more than anybody writes. A text of nothing else
/// would be looked through anew for each of them.
const DEEP: usize = 32;

/// How long the HTML tag, or the address in angle brackets, is that the text begins with.
pub fn tag(text: &str) -> Option<usize> {
    let inside = near(text).strip_prefix('<').filter(|t| t.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!')))?;
    inside.find('>').filter(|end| !inside[..*end].contains('\n')).map(|end| end + 2)
}

/// Where the code ends that begins with `n` backticks.
pub fn code(text: &str, n: usize) -> Option<usize> {
    let text = near(text);
    if n > DEEP {
        return None;
    }
    let mut at = n;
    while let Some(next) = text.get(at..)?.find('`') {
        let run = text[at + next..].bytes().take_while(|b| *b == b'`').count();
        if run == n {
            return Some(at + next);
        }
        at += next + run;
    }
    None
}

/// A link that the text begins with: how long it is, and where its words and its address stand.
pub fn link(text: &str) -> Option<(usize, Range<usize>, Range<usize>)> {
    let text = near(text);
    let (mut deep, mut at) = (0, 0);
    let words = loop {
        match text.as_bytes().get(at)? {
            b'\\' => at += 1,
            b'`' => {
                let n = text[at..].bytes().take_while(|b| *b == b'`').count();
                at += code(&text[at..], n).unwrap_or(0) + n - 1;
            }
            b'[' if deep == DEEP => return None,
            b'[' => deep += 1,
            b']' if deep == 1 => break 1..at,
            b']' => deep -= 1,
            _ => {}
        }
        at += 1;
    };
    // One that names a place further down, as in `[this][1]`, is left as it is.
    if text[at + 1..].starts_with('[') {
        return text[at + 1..].find(']').map(|end| (at + end + 2, words, 0..0));
    }
    let from = at + 2 + text[at + 1..].strip_prefix('(')?.bytes().take_while(|b| *b == b' ').count();
    let rest = &text[from..];
    let (mut deep, mut to) = (0, 0);
    if rest.starts_with('<') {
        to = rest.find('>')? + 1;
    } else {
        for c in rest.chars() {
            match c {
                '(' => deep += 1,
                ')' if deep == 0 => break,
                ')' => deep -= 1,
                c if c.is_whitespace() => break,
                _ => {}
            }
            to += c.len_utf8();
        }
    }
    let end = from + to + rest[to..].find(')')?;
    Some((end + 1, words, from..from + to))
}

/// Finds in a part what may be a file. Words inside a link are left alone.
fn scan(text: &str, from: usize, out: &mut Vec<Spot>) {
    let ends = |c: char| c.is_whitespace() || matches!(c, '`' | '<' | '>' | '"' | '|' | '?' | '*' | '[' | ']' | '(' | ')' | '{' | '}' | ',' | ';' | '“' | '”' | '„' | '«' | '»' | '—' | '!');
    let escape = |at: usize| text.as_bytes()[at] == b'\\' && text.as_bytes().get(at + 1).is_some_and(u8::is_ascii_punctuation) && text.as_bytes()[at + 1] != b'\\';
    let words = |at: Range<usize>, name: &str| Spot { at: from + at.start..from + at.end, form: Form::Words, name: no_line(name.trim()).into() };
    let (mut at, mut torn) = (0, false);
    while at < text.len() {
        let rest = &text[at..];
        let was = std::mem::take(&mut torn);
        if escape(at) {
            (at, torn) = (at + 2, true);
        } else if rest.starts_with('`') {
            let n = rest.bytes().take_while(|b| *b == b'`').count();
            let end = code(rest, n);
            out.extend(end.filter(|end| *end < 500).map(|end| words(at..at + end + n, &rest[n..end])));
            at += end.unwrap_or(0) + n;
        } else if let Some((long, said, to)) = Some(rest.strip_prefix('!').unwrap_or(rest)).filter(|r| r.starts_with('[')).and_then(link) {
            let skip = usize::from(rest.starts_with('!'));
            let name = no_line(&address(rest[skip..][to.clone()].trim_matches(['<', '>']))).to_string();
            let form = if skip == 1 { Form::Picture(rest[skip..][said].into()) } else { Form::Address };
            let place = if skip == 1 { at..at + long + 1 } else { at + to.start..at + to.end };
            if !name.is_empty() {
                out.push(Spot { at: from + place.start..from + place.end, form, name });
            }
            at += long + skip;
        } else if let Some(long) = tag(rest) {
            at += long;
        } else if rest.starts_with(ends) {
            // A name with spaces stands in quotes. The words in them are looked at too.
            let quote = rest.strip_prefix(['"', '“', '„']).map(near).and_then(|r| r.find(['"', '”', '“', '\n']).map(|end| (&r[..end], rest.chars().next().map_or(1, char::len_utf8))));
            out.extend(quote.filter(|(q, _)| q.len() < 500 && q.contains(' ') && !q.contains(['`', '[', '<', '*']) && !kind(no_line(q)).is_empty()).map(|(q, skip)| words(at + skip..at + skip + q.len(), q)));
            at += rest.chars().next().map_or(1, char::len_utf8);
        } else {
            let long = rest.char_indices().find(|(i, c)| ends(*c) || escape(at + i)).map_or(rest.len(), |(i, _)| i);
            let word = &rest[..long];
            let name = word.trim_start_matches(['\'', '~', '‘']).trim_end_matches(['.', ':', '\'', '~', '’']);
            let start = at + (word.len() - word.trim_start_matches(['\'', '~', '‘']).len());
            let whole = !was && !(at + long < text.len() && escape(at + long)) && !text[..start].ends_with('!');
            if whole && name.len() < 500 && !name.contains("://") && (name.contains(['/', '\\']) || !kind(no_line(name)).is_empty()) {
                out.push(words(start..start + name.len(), name));
            }
            at += long.max(1);
        }
    }
}

/// An answer with links to the files it names, and those files. A link has the number of its file, so that one a model
/// writes itself leads to no other file than these.
pub fn linked(folder: &str, text: &str) -> (String, Vec<File>) {
    let mut spots = vec![];
    prose(text).into_iter().for_each(|part| scan(&text[part.clone()], part.start, &mut spots));
    let (mut out, mut done, mut links) = (String::with_capacity(text.len() + 1000), 0, 0);
    let (mut files, mut known) = (Vec::<File>::new(), HashMap::<String, Option<usize>>::new());
    for spot in spots {
        if links == MOST {
            break;
        }
        if spot.at.start < done || !known.contains_key(&spot.name) && known.len() == LOOKED {
            continue;
        }
        let number = *known.entry(spot.name.clone()).or_insert_with(|| {
            let file = find(folder, &spot.name)?;
            files.iter().position(|f| *f == file).or_else(|| {
                files.push(file);
                Some(files.len() - 1)
            })
        });
        let Some(number) = number else { continue };
        let said = &text[spot.at.clone()];
        out += &text[done..spot.at.start];
        out += &match spot.form {
            Form::Words => format!("[{said}](<{LINK}{number}>)"),
            Form::Address => format!("<{LINK}{number}>"),
            Form::Picture(words) => format!("[{}](<{LINK}{number}>)", if words.trim().is_empty() { crate::look::folder(&files[number].name) } else { words }),
        };
        (done, links) = (spot.at.end, links + 1);
    }
    out += &text[done..];
    (out, files)
}

/// The file that a link stands for.
pub fn meant<'a>(files: &'a [File], link: &str) -> Option<&'a File> {
    files.get(link.strip_prefix(LINK)?.parse::<usize>().ok()?)
}

#[cfg(test)]
pub(super) mod tests {
    use super::{File, below, find, kind, linked, meant, no_line, steps};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// A folder of its own for a test, which goes again at the end.
    pub struct Folder(pub PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let path = std::env::temp_dir().canonicalize().unwrap().join(format!("Luma-Shelf-{name}-{}", std::process::id()));
            std::fs::create_dir_all(path.join("work")).unwrap();
            Self(super::short(&path))
        }

        pub fn work(&self) -> String {
            self.0.join("work").display().to_string()
        }

        pub fn put(&self, name: &str) {
            let file = self.0.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, name).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Makes a folder that is another one. Everyone may make these.
    fn junction(at: &str, to: &str) {
        let done = Command::new("cmd").args(["/c", "mklink", "/J", at, to]).output().unwrap();
        assert!(done.status.success(), "{} {}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    }

    /// What a click does: opens it, shows it in Explorer, or nothing, because there is no link.
    fn click(folder: &str, path: &str) -> &'static str {
        match find(folder, path) {
            Some(File { opens: true, .. }) => "opens",
            Some(_) => "shown",
            None => "-",
        }
    }

    #[test]
    fn what_a_click_does_by_the_kind_of_file() {
        let f = Folder::new("kinds");
        let table = [
            ("opens", "a.txt a.md a.log a.json a.csv a.pdf a.html a.png a.JPG a.webp a.rs a.toml"),
            // What runs, what makes something run, and what leads elsewhere.
            ("shown", "a.exe a.bat a.cmd a.ps1 a.vbs a.js a.lnk a.url a.msi a.scr a.reg a.com a.pif a.cpl a.hta a.jar a.wsf a.jse a.vbe a.msc a.chm a.scf a.py a.sh a.inf a.application a.settingcontent-ms a.library-ms a.iso a.vhd a.zip"),
            // Office files, and what is not known here.
            ("shown", "a.docx a.docm a.xlsx a.xlsm a.pptx a.rtf a.one a.sln a.xyz a.p noending .txt"),
            // The last ending counts, whatever stands before it.
            ("shown", "report.pdf.exe photo.png.scr notes.txt.lnk a.txt.js"),
            ("opens", "setup.exe.txt a.b.c.md"),
        ];
        for (does, names) in table {
            for name in names.split(' ') {
                f.put(&format!("work/{name}"));
                assert_eq!(click(&f.work(), name), does, "{name}");
            }
        }
        f.put("work/bill 2026.pdf .exe");
        assert_eq!(click(&f.work(), "bill 2026.pdf .exe"), "shown");
        assert_eq!([kind("a/b.C"), kind("a.b/c"), kind(".git"), kind("a.")], ["c", "", "", ""]);
    }

    #[test]
    fn only_a_plain_name_below_the_folder_is_looked_up() {
        let f = Folder::new("names");
        for name in ["work/a.txt", "work/docs/b c.md", "outside.txt", "work/con.d/x.txt"] {
            f.put(name);
        }
        let (work, top) = (f.work(), f.0.display().to_string());
        let table = [
            ("opens", "a.txt"),
            ("opens", "./a.txt"),
            ("opens", ".\\A.TXT"),
            ("opens", "docs/b c.md"),
            ("opens", "docs\\\\b c.md"),
            ("-", "docs"),
            ("-", "gone.txt"),
            ("-", "a.txt/b"),
            // Out of the folder by steps.
            ("-", "../outside.txt"),
            ("-", "docs/../a.txt"),
            ("-", "..\\work\\a.txt"),
            // Windows drops dots and spaces at the end, so these would be the same file under a name nobody expects.
            ("-", "a.txt."),
            ("-", "a.txt "),
            ("-", "a.txt . ."),
            ("-", "docs./b c.md"),
            ("-", "docs /b c.md"),
            // A second stream of a file, and the first by its full name.
            ("-", "a.txt:x"),
            ("-", "a.txt::$DATA"),
            ("-", "a.txt:x:$DATA"),
            ("-", "docs:x/b c.md"),
            // Devices.
            ("-", "con"),
            ("-", "nul.txt"),
            ("-", "AUX.md"),
            ("-", "com1"),
            ("-", "lpt9.log"),
            ("-", "COM¹.txt"),
            ("-", "con.d/x.txt"),
            ("-", "CONOUT$"),
            // Other computers, and the back doors to them.
            ("-", "\\\\server\\share\\a.txt"),
            ("-", "//server/share/a.txt"),
            ("-", "\\\\?\\C:\\a.txt"),
            ("-", "\\\\.\\pipe\\x"),
            ("-", "\\\\?\\UNC\\server\\share\\a.txt"),
            ("-", "\\??\\C:\\a.txt"),
            ("-", "/\\server\\a.txt"),
            ("-", "\\\\server@SSL@443\\a\\a.txt"),
            // From the top of a drive, or from where a drive is now.
            ("-", "/a.txt"),
            ("-", "\\a.txt"),
            ("-", "C:a.txt"),
            ("-", "C:\\\\\\server\\a.txt"),
            // Signs that hide something, or that no name can have.
            ("-", "a\u{202E}txt.exe"),
            ("-", "a.txt\u{200B}"),
            ("-", "a\0.txt"),
            ("-", "a.*"),
            ("-", "a?txt"),
            ("-", "a.txt\n"),
            ("-", ""),
            ("-", "."),
        ];
        for (does, name) in table {
            assert_eq!(click(&work, name), does, "{name:?}");
        }
        // A whole path: opens below the folder, and is only shown beside it.
        assert_eq!(click(&work, &format!("{work}\\a.txt")), "opens");
        assert_eq!(click(&work, &format!("{}/docs/b c.md", work.replace('\\', "/").to_uppercase())), "opens");
        assert_eq!(click(&work, &format!("{top}\\outside.txt")), "shown");
        assert_eq!(click(&work, &format!("{work}\\..\\outside.txt")), "-");
        f.put("work2/a.txt");
        assert_eq!(click(&work, &format!("{work}2\\a.txt")), "shown");
        assert_eq!(find(&work, "docs/B C.md").unwrap().name, "docs\\b c.md");
        // A folder on another computer is not asked for a path that has a letter.
        assert_eq!(steps("\\\\server\\share"), None);
    }

    #[test]
    fn a_folder_can_be_all_of_a_drive() {
        let names = |folder: &str, path: &str| {
            let (drive, all) = steps(path).unwrap();
            below(folder, drive, &all).map(|steps| steps.join("/"))
        };
        assert_eq!([names("D:\\", "D:\\a.txt"), names("d:/", "D:/docs/a.txt"), names("D:\\", "docs/a.txt")].map(Option::unwrap), ["a.txt", "docs/a.txt", "docs/a.txt"]);
        assert_eq!(names("D:\\work", "D:\\WORK\\a.txt").unwrap(), "a.txt");
        for (folder, path) in [("D:\\", "C:\\a.txt"), ("D:", "D:\\a.txt"), ("D:\\work", "D:\\a.txt"), ("D:\\work", "D:\\work"), ("\\\\server\\share", "D:\\a.txt")] {
            assert_eq!(names(folder, path), None, "{folder} {path}");
        }
        // The top of a drive is no file that somebody could name.
        assert_eq!(steps("D:\\"), None);
    }

    #[test]
    fn links_out_of_the_folder_and_old_short_names_lead_nowhere() {
        let f = Folder::new("links");
        for name in ["work/a.txt", "out/secret.txt", "work/real/b.txt", "work/A long name that is run.txt.exe"] {
            f.put(name);
        }
        let (work, top) = (f.work(), f.0.display().to_string());
        junction(&format!("{work}\\way"), &format!("{top}\\out"));
        junction(&format!("{work}\\near"), &format!("{work}\\real"));
        assert_eq!([click(&work, "way/secret.txt"), click(&work, "near/b.txt"), click(&work, "real/b.txt")], ["-", "-", "opens"]);
        assert_eq!([click(&work, "way"), click(&work, &format!("{work}\\way\\secret.txt"))], ["-", "-"]);
        // Windows lets only some make these.
        let link = |to: &str, name: &str| std::os::windows::fs::symlink_file(to, Path::new(&work).join(name)).is_ok();
        if link(&format!("{top}\\out\\secret.txt"), "sly.txt") && link("\\\\127.0.0.1\\none\\a.txt", "far.txt") {
            assert_eq!([click(&work, "sly.txt"), click(&work, "far.txt")], ["-", "-"]);
        }
        // Not every disk keeps short names.
        let old = Command::new("cmd").args(["/c", "for %I in (\"A long name that is run.txt.exe\") do @echo %~sI"]).current_dir(&work).output().unwrap();
        let old = String::from_utf8_lossy(&old.stdout).trim().to_string();
        let name = old.rsplit('\\').next().unwrap();
        if name.contains('~') {
            assert_eq!(click(&work, name), "-", "{name}");
        }
        // The folder itself may be a link: the person opened it.
        assert_eq!(click(&format!("{work}\\near"), "b.txt"), "opens");
    }

    #[test]
    fn a_line_behind_a_name_is_no_part_of_it() {
        for name in ["a.rs", "a.rs:12", "a.rs:12:5", "a.rs:12-20", "a.rs#L12", "a.rs#L12-L20", "a.rs:12–14"] {
            assert_eq!(no_line(name), "a.rs", "{name}");
        }
        assert_eq!([no_line("a.txt:x"), no_line("C:12"), no_line("a:b:12"), no_line("a.txt::$DATA")], ["a.txt:x", "C:12", "a:b", "a.txt::$DATA"]);
    }

    #[test]
    fn files_in_an_answer_become_links() {
        let f = Folder::new("words");
        for name in ["work/src/main.rs", "work/a.md", "work/my notes.txt", "work/set.exe", "work/Makefile", "work/pic.png", "work/a_b.md"] {
            f.put(name);
        }
        let work = f.work();
        let table = [
            ("See `src/main.rs:12` and a.md.", "See [`src/main.rs:12`](<luma-file:0>) and [a.md](<luma-file:1>)."),
            ("**src/main.rs**, (a.md), 'a.md'; src\\main.rs:3:1:", "**[src/main.rs](<luma-file:0>)**, ([a.md](<luma-file:1>)), '[a.md](<luma-file:1>)'; [src\\main.rs:3:1](<luma-file:0>):"),
            ("In \"my notes.txt\" and `my notes.txt`, not my notes.txt", "In \"[my notes.txt](<luma-file:0>)\" and [`my notes.txt`](<luma-file:0>), not my notes.txt"),
            ("[the code](src/main.rs#L3 \"x\") [notes](<my notes.txt>) [n](my%20notes.txt)", "[the code](<luma-file:0> \"x\") [notes](<luma-file:1>) [n](<luma-file:1>)"),
            ("![A picture](pic.png) ![](pic.png)", "[A picture](<luma-file:0>) [pic.png](<luma-file:0>)"),
            ("- `Makefile`\n    - a_b.md\n\n| a.md | x |", "- [`Makefile`](<luma-file:0>)\n    - [a_b.md](<luma-file:1>)\n\n| [a.md](<luma-file:2>) | x |"),
            ("``src/main.rs`` `` ` `` `a.md", "[``src/main.rs``](<luma-file:0>) `` ` `` `[a.md](<luma-file:1>)"),
        ];
        for (text, is) in table {
            assert_eq!(linked(&work, text).0, is);
        }
        // These stay as they are: code, HTML, web addresses, links to elsewhere, and names that are not there.
        for text in [
            "```\na.md\n```",
            "- ```rust\n  a.md\n  ```",
            "Now:\n\n    a.md\n    src/main.rs\n",
            "~~~\n```\na.md\n~~~",
            "```\na.md",
            "<details>\na.md\n</details>",
            "https://example.com/a.md <https://example.com/src/main.rs>",
            "[a.md](https://example.com) [`a.md`](https://example.com) [see a.md][1]\n\n[1]: a.md",
            "gone.md, `b.md`, and/or, e.g. this, 1.5, `main`",
            "\\\\server\\share\\a.md `\\\\server\\share\\a.md` [x](//server/share/a.md) [x](file://server/a.md)",
            "x\\_a.md",
            "`a.md:other` `../a.md`",
            "![x](https://example.com/a.png)",
        ] {
            assert_eq!(linked(&work, text), (text.to_string(), vec![]));
        }
        // The words of a link can say anything. Where it leads is what counts.
        let (text, files) = linked(&work, "[a.md](set.exe) [x](luma-file:7)");
        assert!(text.starts_with("[a.md](<luma-file:0>)") && !files[0].opens && files[0].name == "set.exe");
        assert!(meant(&files, "luma-file:0").is_some() && meant(&files, "luma-file:7").is_none() && meant(&files, "https://x").is_none() && meant(&files, "luma-file:-1").is_none());
        // Prose goes on after code.
        assert_eq!(linked(&work, "```\na.md\n```\na.md").0, "```\na.md\n```\n[a.md](<luma-file:0>)");
        assert_eq!(linked(&work, "Ünïcode … a.md → „a.md“ ✅a.md").1.len(), 1);
    }

    /// Words of every kind, put together at random. Nothing may fall over, and without its links the text is what it was.
    #[test]
    fn any_text_comes_through_whole() {
        let f = Folder::new("any");
        ["work/a.md", "work/ü b.txt"].iter().for_each(|n| f.put(n));
        let bits = ["a.md", "`", "``", "```", "\n", "\n\n", " ", "[", "]", "(", ")", "](", "![", "<", ">", "\\", "é", "…", "“", "”", "\"", "ü b.txt", "ü%20b.txt", "%", "%é", ":12", "#L3", "- ", "    ", "|", "*", "~~~", "!", "'", "‘", "https://x/", "file:///", "\t", "😀", "\u{202E}", ".", "/"];
        let mut seed = 7u64;
        for _ in 0..4000 {
            let text: String = (0..24).map(|_| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); bits[(seed >> 33) as usize % bits.len()] }).collect();
            let (out, files) = linked(&f.work(), &text);
            assert!(files.len() <= 2, "{text:?}");
            if files.is_empty() {
                assert_eq!(out, text);
            }
        }
    }

    #[test]
    fn an_answer_gets_no_more_than_fifty_links() {
        let f = Folder::new("many");
        for i in 0..60 {
            f.put(&format!("work/f{i}.md"));
        }
        let text: String = (0..60).map(|i| format!("- `f{i}.md` and f{i}.md\n")).collect();
        let (out, files) = linked(&f.work(), &text);
        assert_eq!((out.matches("](<luma-file:").count(), files.len()), (50, 25));
        // A text made to be slow is not.
        let start = std::time::Instant::now();
        linked(&f.work(), &"[`a\\_\"b/c.d ".repeat(20_000));
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }
}
