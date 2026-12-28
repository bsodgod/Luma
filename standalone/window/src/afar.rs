//! Finds what in a folder would make OMP fetch a file from another computer (`//server/share`), or one that holds keys, as
//! soon as a chat starts. Windows offers such a computer the person's sign-in, and what a chat reads goes to the model's
//! maker, so a folder must not choose either.

use crate::folders::{self, Is};
use crate::jobs::mapped;
use crate::recipes::holds_keys;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The files with instructions that OMP reads in a project and in the folders above it.
const TOLD: [&str; 8] = ["AGENTS.md", "SYSTEM.md", "CLAUDE.md", "CLAUDE.local.md", "GEMINI.md", "WATCHDOG.md", "WATCHDOG.yml", "WATCHDOG.yaml"];
const PLACES: [&str; 5] = ["", ".omp", ".claude", ".agent", ".agents"];
/// How often OMP goes from one file to the next that it names.
const HOPS: usize = 5;
/// In place of a name, where a file hides it.
const UNCLEAR: &str = "unclear which";
const ENDS: [char; 11] = ['.', ',', ';', ':', '!', '?', ')', ']', '}', '"', '\''];

/// What is looked through of them at most, so that a folder cannot hold up the window. OMP puts all of it before every
/// message, so nobody works with more than this.
const FILES: usize = 300;
const NAMES: usize = 3000;
const SIZE: u64 = 1024 * 1024;

type Other<'a> = &'a dyn Fn(&str) -> Option<String>;

/// What keeps a chat from starting in a folder.
#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// This file leads to that computer.
    Away(PathBuf, String),
    /// This line of this file would put that one, which may hold keys, into the chat.
    Keys(PathBuf, usize, PathBuf),
    /// This file is itself a link to one.
    Link(PathBuf, PathBuf),
    Large(PathBuf),
    /// What this file names is too much in all.
    Many(PathBuf),
}

impl Trouble {
    pub fn why(&self) -> String {
        // Both lie in one folder most of the time, and long paths hide what the sentence says.
        let short = |keys: &Path, file: &Path| file.parent().and_then(|dir| keys.strip_prefix(real(dir)?).ok().map(PathBuf::from)).unwrap_or(keys.into()).display().to_string();
        match self {
            Self::Away(file, server) => format!("{} leads to another computer ({server}). OMP would connect to it at once, and Windows may offer it your sign-in. Take that out of the file, or use Full access if you trust this folder.", file.display()),
            Self::Keys(file, line, keys) => format!("{} would put {} into every chat in this folder: line {line} names it. That file may hold keys, and what a chat reads goes to the model's maker. Take that name out of the line, then try again.", file.display(), short(keys, file)),
            Self::Link(file, keys) => format!("{} is a link to {}, which may hold keys. Every chat in this folder would read it. Take the link away, then try again.", file.display(), keys.display()),
            Self::Large(file) => format!("{} goes into every chat in this folder, and is too large to check for what it brings along, such as files with keys. Make it smaller, then try again.", file.display()),
            Self::Many(file) => format!("{} names more than can be checked for keys. All of it would go into every chat in this folder. Name fewer files there, then try again.", file.display()),
        }
    }
}

/// The computer a path leads to, if it is not this one.
fn server(path: &str) -> Option<String> {
    let path = path.trim().replace('\\', "/").to_lowercase();
    let rest = path.strip_prefix("//").map(|rest| rest.trim_start_matches('/'));
    // `\\.\`, `\\?\` and `\??\` reach anything Windows knows, and from there `..` leads on to anything else.
    let device = rest.and_then(|rest| rest.strip_prefix("?/").or(rest.strip_prefix("./"))).or(path.strip_prefix("/??/"));
    if let Some(at) = device.map(|at| at.trim_start_matches('/')) {
        let name = if at.as_bytes().get(1) == Some(&b':') { None } else { Some(at.strip_prefix("unc/").and_then(|at| at.split('/').next()).unwrap_or(UNCLEAR)) };
        return if at.contains("..") { Some(UNCLEAR.into()) } else { name.map(Into::into) };
    }
    let name = rest?.split('/').next()?;
    // A computer's name has no colon, but a Bazel label (`@//app:build`) does.
    (!name.is_empty() && !name.contains(':')).then(|| name.into())
}

/// Where a file really lies, past links and short names, if it is there.
fn real(file: &Path) -> Option<PathBuf> {
    let path = file.canonicalize().ok()?.to_string_lossy().into_owned();
    Some(path.strip_prefix(r"\\?\UNC\").map(|rest| format!(r"\\{rest}")).or(path.strip_prefix(r"\\?\").map(String::from)).unwrap_or(path).into())
}

/// What in a project stands in the way of a chat. `closed`: where keys lie. With `full` access a folder may lead to another
/// computer, but what holds keys still does not go to a model unasked.
pub fn trouble(project: &Path, home: &Path, closed: &[String], full: bool) -> Option<Trouble> {
    // A project may name the computer it lies on itself.
    let own = server(&project.to_string_lossy());
    let other = |path: &str| server(path).filter(|name| Some(name) != own.as_ref());
    // What lies in the person's own folder is theirs, not the project's.
    let dirs = project.ancestors().take_while(|dir| !dir.as_os_str().eq_ignore_ascii_case(home));
    let closed: Vec<_> = closed.iter().map(|path| real(Path::new(path)).unwrap_or(path.into()).to_string_lossy().to_lowercase()).collect();
    let keys = |file: &Path, dir: &Path| likely(file, dir) || closed.iter().any(|place| Path::new(&file.to_string_lossy().to_lowercase()).starts_with(place));
    dirs.into_iter().find_map(|dir| {
        let away = if full { None } else { repository(dir, &other).or_else(|| plugins(dir, &other)) };
        away.map(|(file, server)| Trouble::Away(file, server)).or_else(|| told(dir, home, &other, &keys, full))
    })
}

/// Whether a file that is named in the folder `dir` is likely to hold keys. Notes, an example of a `.env` and the folder's
/// own list of colors called "tokens" do not: here a mistake would not ask once more, but close the whole folder.
fn likely(file: &Path, dir: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let ends = |all: &[&str]| all.iter().any(|end| name.ends_with(end));
    let signs = || ["access", "auth", "api", "bot", "refresh", "session"].iter().any(|word| name.contains(word));
    let colors = || name.contains("tokens") && ends(&[".json", ".yml", ".yaml"]) && !signs() && real(dir).is_some_and(|dir| file.starts_with(dir));
    let none = ends(&[".md", ".example", ".sample", ".template", ".dist"]) || colors();
    holds_keys(&if none { file.with_file_name("") } else { file.into() }.to_string_lossy())
}

/// Git and Jujutsu look for a repository elsewhere if one of these files says so.
fn repository(dir: &Path, other: Other) -> Option<(PathBuf, String)> {
    let mut files = ["commondir", ".git/commondir", ".jj/repo", ".jj/repo/store/git_target"].map(|name| dir.join(name)).to_vec();
    let git = dir.join(".git");
    if let Some(at) = text(&git).as_deref().and_then(|text| text.trim().strip_prefix("gitdir:")) {
        if let Some(name) = other(at) {
            return Some((git, name));
        }
        files.push(dir.join(at.trim()).join("commondir"));
    }
    files.into_iter().find_map(|file| other(&text(&file)?).map(|name| (file, name)))
}

fn plugins(dir: &Path, other: Other) -> Option<(PathBuf, String)> {
    fn walk(value: &Value, other: Other) -> Option<String> {
        match value {
            Value::String(text) => other(text),
            Value::Array(all) => all.iter().find_map(|one| walk(one, other)),
            Value::Object(all) => all.values().find_map(|one| walk(one, other)),
            _ => None,
        }
    }
    let list = dir.join(".omp/plugins/installed_plugins.json");
    let name = walk(&serde_json::from_str(&text(&list)?).ok()?, other)?;
    Some((list, name))
}

fn told(dir: &Path, home: &Path, other: Other, keys: &dyn Fn(&Path, &Path) -> bool, full: bool) -> Option<Trouble> {
    let (mut seen, mut read, mut size, mut drives) = (HashSet::new(), 0, 0, HashMap::new());
    // Each with the file and the line that name it.
    let mut next: Vec<(PathBuf, Option<(PathBuf, usize)>)> = PLACES.iter().flat_map(|place| TOLD.map(|name| (dir.join(place).join(name), None))).collect();
    for _ in 0..=HOPS {
        for (file, by) in std::mem::take(&mut next) {
            if !seen.insert(file.clone()) {
                continue;
            }
            if let Some((by, _)) = by.as_ref().filter(|_| seen.len() > NAMES) {
                return Some(Trouble::Many(by.clone()));
            }
            // If the other computer behind a drive is off, each name on it would hold up the window anew.
            if let Some(drive) = file.ancestors().last().filter(|_| mapped(&file)) && *drives.entry(drive.to_path_buf()).or_insert_with(|| folders::look(drive)) != Is::There {
                continue;
            }
            let Some(about) = std::fs::metadata(&file).ok().filter(|about| about.is_file()) else { continue };
            if let Some(keys) = real(&file).filter(|real| keys(real, dir)) {
                return Some(by.map_or_else(|| Trouble::Link(file, keys.clone()), |(by, line)| Trouble::Keys(by, line, keys.clone())));
            }
            (read, size) = (read + 1, size + about.len());
            if read > FILES || size > SIZE {
                return Some(by.filter(|_| about.len() <= SIZE).map_or(Trouble::Large(file), |(by, _)| Trouble::Many(by)));
            }
            let Some(text) = text(&file) else { continue };
            let names = if file.extension().is_some_and(|kind| kind == "yml" || kind == "yaml") { loosely(&text) } else { imports(&text) };
            for (line, name) in names {
                let (base, path) = name.strip_prefix("~/").map_or((file.parent()?, name.as_str()), |rest| (home, rest));
                if let Some(server) = other(path) {
                    // Not even to look for keys is it gone to.
                    if full {
                        continue;
                    }
                    return Some(Trouble::Away(file, server));
                }
                // `C:notes.md` means a file next to this one.
                let beside = path.as_bytes().get(1) == Some(&b':') && !matches!(path.as_bytes().get(2), Some(b'/' | b'\\'));
                next.push((base.join(if beside { &path[2..] } else { path }), Some((file.clone(), line))));
            }
        }
    }
    None
}

/// A file's text, the way OMP reads it.
fn text(file: &Path) -> Option<String> {
    let bytes = std::fs::read(file).ok()?;
    if let Some(wide) = bytes.strip_prefix(b"\xFF\xFE") {
        let units: Vec<_> = wide.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    Some(String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).into_owned())
}

/// The files a text names as `@path`, with the line. This follows OMP's `discovery/at-imports.ts` step by step: it leaves out code,
/// where `@//` is common, and must not miss a file that OMP finds.
fn imports(text: &str) -> Vec<(usize, String)> {
    let (mut out, mut fence) = (vec![], None);
    for (number, line) in (1..).zip(text.split('\n')) {
        let start = line.trim_start_matches([' ', '\t']);
        let mark = start.chars().next().filter(|c| "`~".contains(*c)).map(|c| (c, start.len() - start.trim_start_matches(c).len())).filter(|(_, len)| *len >= 3);
        match (fence, mark) {
            (None, Some(_)) => fence = mark,
            (Some((open, least)), Some((close, len))) if open == close && len >= least => fence = None,
            (Some(_), _) => {}
            (None, None) => {
                // `code`: how many runs of backticks end before `counted`.
                let (mut from, mut counted, mut code) = (0, 0, 0);
                while let Some(at) = line[from..].find('@').map(|at| from + at) {
                    from = at + 1;
                    let begins = at == 0 || line[..at].ends_with([' ', '\t']);
                    if !begins || !line[from..].starts_with(|c: char| c.is_ascii_alphanumeric() || "./~_-".contains(c)) {
                        continue;
                    }
                    let name = name(&line[from..]);
                    from += name.len();
                    // Each run of backticks begins or ends a piece of code.
                    code += line[counted..at].split('`').skip(1).filter(|after| !after.is_empty()).count();
                    counted = at;
                    let name = name.trim_end_matches(ENDS);
                    if code % 2 == 0 && !name.is_empty() {
                        out.push((number, name.replace("\\ ", " ")));
                    }
                }
            }
        }
    }
    out
}

/// The path at the start of a text. It ends at a space without a `\` before it.
fn name(text: &str) -> &str {
    let mut before = ' ';
    let end = text.char_indices().find(|(_, c)| {
        // What JavaScript takes for a space.
        let space = *c == '\u{FEFF}' || c.is_whitespace() && *c != '\u{85}';
        let ends = space && !(*c == ' ' && before == '\\');
        before = *c;
        ends
    });
    &text[..end.map_or(text.len(), |(at, _)| at)]
}

/// The same for a settings file, where quotes and escapes can hide a path. It finds more than OMP does.
fn loosely(text: &str) -> Vec<(usize, String)> {
    let names = |(number, line): (usize, &str)| line.split('@').skip(1).map(|rest| (number, name(rest).trim_end_matches(ENDS).to_string())).collect::<Vec<_>>();
    let mut out: Vec<_> = (1..).zip(text.split('\n')).flat_map(names).collect();
    let hidden = ["@", "\\x40", "\\u0040", "\\U00000040"].iter().any(|at| text.contains(at));
    if hidden && text.split('\\').skip(1).any(|after| after.is_empty() || after.starts_with(['x', 'u', 'U', '/', '\r', '\n'])) {
        out.push((0, format!("//{UNCLEAR}")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_path_to_another_computer() {
        for path in ["//Nas/a", r"\\nas\a", r"/\nas/a", "//?/UNC/nas/a", r"\\?\UNC\nas\a", " //nas/a\n", "//nas"] {
            assert_eq!(server(path).as_deref(), Some("nas"), "{path}");
        }
        for path in ["/a//b", "C://a", "//?/C:/a", r"\\?\C:\a", r"\??\C:\a", "a//b", "", "//", "//app:build", "//app/x:build"] {
            assert_eq!(server(path).filter(|name| name != "app"), None, "{path}");
        }
        assert_eq!(server(r"\??\UNC\nas\a").as_deref(), Some("nas"));
        for path in ["//./C:/../UNC/nas/a", "//./C:/a b/../../UNC/nas/a", "//./UNC/one/../nas/a", r"\\.\GLOBALROOT\??\UNC\nas\a"] {
            assert_eq!(server(path).as_deref(), Some(UNCLEAR), "{path}");
        }
    }

    #[test]
    fn finds_the_files_a_text_names() {
        let imports = |text: &str| imports(text).into_iter().map(|(_, name)| name).collect::<Vec<_>>();
        assert_eq!(super::imports("one\r\ntwo @a @b\n@c"), [(2, "a".into()), (2, "b".into()), (3, "c".into())]);
        assert_eq!(super::loosely("a: '@x'\nb: \"@y\""), [(1, "x".into()), (2, "y".into())]);
        assert_eq!(imports("@a.md, see @b\\ c.md).\nme@x.com `@d` @e `` ` `` @code\n```\n@g\n~~~\n```\n\t@~/h\r"), ["a.md", "b c.md", "e", "~/h"]);
        assert_eq!(imports("bazel `build @//foo:bar` or\n```sh\nbuild @//foo\n```"), [""; 0]);
        assert_eq!(imports("x\u{85}@a @b\u{85}c"), ["b\u{85}c"]);
        assert_eq!(imports("````\n```\n@a\n````\n@b"), ["b"]);
        let long = "`a` @b ".repeat(40_000);
        let from = std::time::Instant::now();
        assert_eq!(imports(&long).len(), 40_000);
        assert!(from.elapsed().as_millis() < 500, "{:?}", from.elapsed());
    }

    /// A folder with these files, and what is found in it.
    fn found(files: &[(&str, &[u8])], full: bool) -> Option<Trouble> {
        let here = std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4()));
        let work = here.join("home/code/work");
        for (name, text) in files {
            let file = work.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let said = trouble(&work, &here.join("Home"), &[work.join("closed").to_string_lossy().into_owned()], full);
        std::fs::remove_dir_all(here).unwrap();
        said
    }

    #[test]
    fn a_folder_puts_no_keys_into_a_chat() {
        let short = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
        let keys = |files: &[(&str, &[u8])], full| found(files, full).map(|one| match &one {
            Trouble::Keys(by, _, keys) => (short(by), short(keys)),
            _ => panic!("{one:?}"),
        });
        for full in [false, true] {
            for (name, line) in [("secret/id_ed25519", "@secret/id_ed25519"), (".env", "See @.env."), ("closed/list", "@closed/list"), (".ssh/config", "@.SSH/config"), (".ssh/notes.md", "@.ssh/notes.md")] {
                assert_eq!(keys(&[("AGENTS.md", line.as_bytes()), (name, b"made up")], full), Some(("AGENTS.md".into(), name.rsplit('/').next().unwrap().into())), "{line}");
            }
            // Through another file, and with one that leads away beside it.
            let next: &[(&str, &[u8])] = &[("AGENTS.md", b"@a.md"), ("a.md", b"@.env"), (".env", b"")];
            assert_eq!(keys(next, full), Some(("a.md".into(), ".env".into())));
            assert_eq!(keys(&[("AGENTS.md", b"@.env @.env.example @about/passwords.md @design-tokens.json"), (".env.example", b""), ("about/passwords.md", b""), ("design-tokens.json", b"")], full), None);
        }
        assert_eq!(keys(&[("AGENTS.md", b"@//nas/a @.env"), (".env", b"")], true), Some(("AGENTS.md".into(), ".env".into())));
        for name in ["tokens.env", "prod-tokens.pem", ".env.tokens", "access_tokens.json", "auth-tokens.yml", "tokens.txt"] {
            assert_eq!(keys(&[("AGENTS.md", format!("@{name}").as_bytes()), (name, b"")], true).map(|k| k.1), Some(name.into()));
        }
        // A list of colors is one of the project's own.
        assert_eq!(keys(&[("AGENTS.md", b"@../x/tokens.json"), ("../x/tokens.json", b"")], true).map(|k| k.1), Some("tokens.json".into()));
        assert_eq!(found(&[("AGENTS.md", b"@//nas/a"), (".git", b"gitdir: //nas/a")], true), None);
    }

    #[test]
    fn what_is_too_large_to_look_through_starts_no_chat() {
        let long = vec![b'a'; SIZE as usize + 1];
        let name = |file: PathBuf| file.file_name().unwrap().to_string_lossy().into_owned();
        let much = |files: &[(&str, &[u8])], full| match found(files, full) {
            Some(Trouble::Large(file)) => Some(("large", name(file))),
            Some(Trouble::Many(file)) => Some(("many", name(file))),
            None => None,
            other => panic!("{other:?}"),
        };
        // Also with Full access: behind it could stand a file with keys that nobody looked for.
        for full in [false, true] {
            assert_eq!(much(&[("AGENTS.md", b"@a.md\n@.env"), ("a.md", &long), (".env", b"")], full), Some(("large", "a.md".into())));
            assert_eq!(much(&[("AGENTS.md", b"@.env"), ("SYSTEM.md", &long), (".env", b"")], full), Some(("large", "SYSTEM.md".into())));
            assert_eq!(much(&[("AGENTS.md", &long[2..])], full), None);
            let many: String = (0..=NAMES).map(|at| format!("@{at} ")).collect();
            assert_eq!(much(&[("AGENTS.md", many.as_bytes())], full), Some(("many", "AGENTS.md".into())));
        }
        // It is not the last small one that is too large.
        let half = &long[SIZE as usize / 2..];
        assert_eq!(much(&[("AGENTS.md", b"@a.md @b.md @c.md"), ("a.md", half), ("b.md", half), ("c.md", b"c")], false), Some(("many", "AGENTS.md".into())));
    }

    #[test]
    fn says_what_is_in_the_way() {
        let (file, keys) = (PathBuf::from("AGENTS.md"), PathBuf::from("id_x"));
        let all = [Trouble::Away(file.clone(), "nas".into()), Trouble::Keys(file.clone(), 7, keys.clone()), Trouble::Link(file.clone(), keys), Trouble::Large(file.clone()), Trouble::Many(file)].map(|one| one.why());
        assert!(all.iter().all(|why| why.starts_with("AGENTS.md ") && why.ends_with('.')));
        assert!(all[0].contains("(nas)") && all[1].contains("would put id_x into") && all[1].contains("line 7 ") && all[2].contains("is a link to id_x,"));
    }

    #[test]
    fn finds_what_leads_a_chat_away() {
        let here = std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4()));
        let work = here.join("home/code/work");
        let found = |files: &[(&str, &[u8])]| {
            let _ = std::fs::remove_dir_all(&here);
            for (name, text) in files {
                let file = work.join(name);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
            trouble(&work, &here.join("Home"), &[], false).map(|one| match one {
                Trouble::Away(file, server) => (file.file_name().unwrap().to_string_lossy().into_owned(), server),
                other => panic!("{other:?}"),
            })
        };
        let hit = |file: &str| Some((file.to_string(), "nas".to_string()));
        assert_eq!(found(&[("AGENTS.md", b"@//nas/a")]), hit("AGENTS.md"));
        assert_eq!(found(&[("AGENTS.md", b"\xFF\xFE@\0/\0/\0n\0a\0s\0")]), hit("AGENTS.md"));
        assert_eq!(found(&[("../CLAUDE.md", b"\xEF\xBB\xBF@~///nas/a")]), hit("CLAUDE.md"));
        assert_eq!(found(&[("../../CLAUDE.md", b"@//nas/a")]), None);
        assert_eq!(found(&[(".claude/CLAUDE.md", b"@../a.md"), ("a.md", b"@C:b.md"), ("b.md", b"@/\\nas/a")]), hit("b.md"));
        assert_eq!(found(&[("WATCHDOG.yml", b"instructions: '@//nas/a'")]), hit("WATCHDOG.yml"));
        assert_eq!(found(&[("WATCHDOG.yml", b"instructions: \"\\x40//nas/a\"")]).unwrap().1, UNCLEAR);
        assert_eq!(found(&[("WATCHDOG.yml", b"instructions: \"a\\\\b C:\\\\Work\"")]), None);
        assert_eq!(found(&[(".agents/SYSTEM.md", b"@//nas/a")]), hit("SYSTEM.md"));
        assert_eq!(found(&[(".git", b"gitdir: //nas/a\n")]), hit(".git"));
        assert_eq!(found(&[(".git", b"gitdir: ../g"), ("../g/commondir", b"//nas/a")]), hit("commondir"));
        assert_eq!(found(&[(".omp/plugins/installed_plugins.json", br#"{"plugins":{"a@b":[{"installPath":"\\\\nas\\a"}]}}"#)]), hit("installed_plugins.json"));
        assert_eq!(found(&[("AGENTS.md", b"@AGENTS.md @a.md"), ("a.md", b"@AGENTS.md"), (".git/HEAD", b"ref: x")]), None);
        std::fs::remove_dir_all(here).unwrap();
    }
}
