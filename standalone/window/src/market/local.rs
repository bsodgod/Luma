//! Things that lie on this PC: a folder with a skill or a plugin in it, or a text alone. They are read as they are, and go
//! through the same reader, checks and question as what comes from GitHub.

/// For the page of a skill that nobody knows, which has to show it as Find shows a stranger's text.
pub use super::plain::text as as_it_is;

use super::{Entry, File, Kind, License, Load, Look, Source, Stuff, Trouble, Via, What, names, odd, read};
use crate::Luma;
use crate::phone::gate::{hash, hex};
use crate::skills::{Mine, Paper};
use gpui_kit::*;
use serde_json::Value;
use std::fs;
use std::io::{self, ErrorKind, Read as _};
use std::path::{Path, PathBuf};

const MAIN: &str = "SKILL.md";
/// The cards that make a folder a plugin, whatever stands in them.
const CARDS: [&str; 5] = [".claude-plugin/plugin.json", ".codex-plugin/plugin.json", ".cursor-plugin/plugin.json", ".github/plugin/plugin.json", ".plugin/plugin.json"];
/// Much has this name that is no plugin, so its text has to say what it is.
const BARE_CARD: &str = "plugin.json";
const STANDARD: &str = "https://agent-plugins.org/schemas/";
/// Without a card, one of these makes a folder a plugin.
const HOLDS: [&str; 3] = ["skills", "commands", "agents"];
const TERMS: [&str; 3] = ["LICENSE", "LICENCE", "COPYING"];
const MB: u64 = 1024 * 1024;
/// So many bytes may be in it.
const LARGEST: u64 = 20 * MB;
/// Nobody walks further than this through a folder that was picked by mistake.
const WALK: usize = 5_000;

const NEITHER: &str = "There is no skill or plugin in this folder. Pick the folder in which its SKILL.md lies.";
const OTHER_FILE: &str = "Pick a folder with a SKILL.md in it, or a text that ends in .md.";

/// Reads a thing of this PC, whole. A SKILL.md or a card stands for its folder. It can take a moment, so it belongs in the
/// background.
pub fn load(path: &Path) -> Result<Load, Trouble> {
    let path = full(path);
    let about = fs::metadata(&path).map_err(|e| cannot(&path, &e))?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if about.is_dir() {
        return folder(&path);
    }
    if name.eq_ignore_ascii_case(MAIN) {
        return folder(path.parent().unwrap_or(&path));
    }
    let card = CARDS.iter().find(|card| path.ends_with(card)).or(Some(&BARE_CARD).filter(|card| path.ends_with(card)));
    if let Some(dir) = card.and_then(|card| path.ancestors().nth(Path::new(card).components().count())) {
        return folder(dir);
    }
    if names::end(&name) != "md" {
        return Err(Trouble::No(OTHER_FILE.into()));
    }
    single(&path, &name, about.len())
}

/// The path as it is kept and compared: whole, and without a sign at its end.
fn full(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or(path.into()).components().collect()
}

fn cannot(path: &Path, e: &io::Error) -> Trouble {
    match e.kind() {
        ErrorKind::NotFound => Trouble::Gone,
        _ => Trouble::Other(format!("{} cannot be read: {e}", path.display())),
    }
}

/// What a folder is, by a few names in it. Somebody may pick a whole drive, so this comes before all else.
fn kind(dir: &Path) -> Option<What> {
    let bare = || {
        let mut text = String::new();
        let read = fs::File::open(dir.join(BARE_CARD)).and_then(|file| file.take(MB).read_to_string(&mut text));
        read.is_ok() && serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).is_ok_and(|card| card["$schema"].as_str().is_some_and(|schema| schema.starts_with(STANDARD)))
    };
    match () {
        _ if CARDS.iter().any(|card| dir.join(card).is_file()) || bare() => Some(What::Plugin),
        _ if dir.join(MAIN).is_file() => Some(What::Skill),
        _ if HOLDS.iter().any(|name| dir.join(name).is_dir()) => Some(What::Plugin),
        _ => None,
    }
}

/// The files of a folder with their sizes, by their paths in it. Nothing is opened yet.
fn walk(dir: &Path) -> Result<Vec<Entry>, Trouble> {
    let (mut all, mut next, mut seen) = (vec![], vec![(dir.to_path_buf(), String::new())], 0);
    while let Some((at, above)) = next.pop() {
        for entry in fs::read_dir(&at).map_err(|e| cannot(&at, &e))? {
            let entry = entry.map_err(|e| cannot(&at, &e))?;
            seen += 1;
            if seen > WALK {
                return Err(Trouble::TooLarge(format!("more than {} files", super::plain::commas(WALK))));
            }
            let raw = entry.file_name();
            let Some(name) = raw.to_str() else { return Err(Trouble::Name(raw.to_string_lossy().into_owned())) };
            // Its history is of no use to a model, and can hold what was taken out on purpose.
            if name.eq_ignore_ascii_case(".git") {
                continue;
            }
            let path = if above.is_empty() { name.to_string() } else { format!("{above}/{name}") };
            let kind = entry.file_type().map_err(|e| cannot(&entry.path(), &e))?;
            match () {
                _ if kind.is_symlink() => return Err(Trouble::Link(path)),
                _ if kind.is_dir() => next.push((entry.path(), path)),
                _ => {
                    let size = entry.metadata().map_err(|e| cannot(&entry.path(), &e))?.len();
                    all.push(Entry { path, mode: "100644".into(), size, ..Default::default() });
                }
            }
        }
    }
    all.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(all)
}

/// Whether it is not too much, and Windows can have the names. All of this is known before a file is opened.
fn fits(all: &[Entry], what: What) -> Result<(), Trouble> {
    let most = if what == What::Skill { 200 } else { 1000 };
    let size: u64 = all.iter().map(|e| e.size).sum();
    if all.len() > most {
        return Err(Trouble::files(all.len()));
    }
    if size > LARGEST {
        return Err(Trouble::TooLarge(format!("{} MB", size.div_ceil(MB))));
    }
    if let Some(long) = all.iter().find(|e| e.size > names::LONGEST as u64 && names::stuff(&e.path, &[]) == Stuff::Text) {
        return Err(Trouble::TooLarge(format!("{} has {:.1} MB", long.path, long.size as f64 / MB as f64)));
    }
    names::refuse(all)
}

/// The bytes of a file, no more than it had a moment ago.
fn bytes(file: &Path, size: u64) -> Result<Vec<u8>, Trouble> {
    let mut all = vec![];
    fs::File::open(file).and_then(|file| file.take(size + 1).read_to_end(&mut all)).map_err(|e| cannot(file, &e))?;
    if all.len() as u64 != size {
        return Err(Trouble::Other(format!("{} changed while Luma read it. Try again.", file.display())));
    }
    Ok(all)
}

/// What stands where GitHub has a commit: a sum over the names and the bytes, cut to the length of one.
fn sum(files: &[File]) -> Result<String, Trouble> {
    let mut all = vec![];
    for file in files {
        all.extend(file.path.bytes().chain([0]).chain(file.bytes.len().to_string().bytes()).chain([0]));
        all.extend_from_slice(&file.bytes);
    }
    let sum = hash(&all).ok_or_else(|| Trouble::Other("Windows could not work out a sum over the files.".into()))?;
    Ok(hex(&sum).chars().take(40).collect())
}

fn folder(dir: &Path) -> Result<Load, Trouble> {
    let what = kind(dir).ok_or_else(|| Trouble::No(NEITHER.into()))?;
    let all = walk(dir)?;
    fits(&all, what)?;
    let read = |e: &Entry| Ok(File { bytes: bytes(&dir.join(&e.path), e.size)?.into(), path: e.path.clone() });
    let files = all.iter().map(read).collect::<Result<Vec<_>, Trouble>>()?;
    let called = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
    whole(dir, what, called, files)
}

fn single(path: &Path, name: &str, size: u64) -> Result<Load, Trouble> {
    if size > names::LONGEST as u64 {
        return Err(Trouble::TooLarge(format!("{name} has {:.1} MB", size as f64 / MB as f64)));
    }
    let called = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut files = vec![File { path: MAIN.into(), bytes: bytes(path, size)?.into() }];
    // Terms that lie beside it are not in it, so they stand where those from above a thing do.
    files.extend(terms_beside(path).map(|terms| File { path: "../LICENSE".into(), bytes: terms.into() }));
    whole(path, What::Skill, called, files)
}

/// The text of the terms in the same folder, under one of their usual names. The folder is not gone through: it may be the
/// one for downloads.
fn terms_beside(path: &Path) -> Option<Vec<u8>> {
    let all = TERMS.iter().flat_map(|name| ["", ".txt", ".md"].map(|end| path.with_file_name(format!("{name}{end}"))));
    let (file, about) = all.filter_map(|file| fs::symlink_metadata(&file).ok().map(|about| (file, about))).find(|(_, about)| about.is_file() && about.len() <= names::LONGEST as u64)?;
    bytes(&file, about.len()).ok().filter(|terms| names::letters(terms).is_some())
}

/// `called` is the name of the folder or of the text, for a thing that has none of its own.
fn whole(at: &Path, what: What, called: String, files: Vec<File>) -> Result<Load, Trouble> {
    let (own, says) = match what {
        What::Skill => {
            let main = files.iter().find(|f| f.path == MAIN).or_else(|| files.iter().find(|f| f.path.eq_ignore_ascii_case(MAIN)));
            let text = main.and_then(|f| names::letters(&f.bytes)).ok_or_else(|| Trouble::No(format!("{} is not a text.", main.map_or(MAIN, |f| &f.path))))?;
            let paper = Paper::read(text);
            (paper.name, paper.more.iter().find_map(|line| line.strip_prefix("license:")).unwrap_or_default().to_string())
        }
        What::Plugin => {
            let card = CARDS.iter().chain([&BARE_CARD]).find_map(|card| files.iter().find(|f| f.path == *card));
            let card = card.and_then(|f| f.text()).and_then(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok()).unwrap_or_default();
            let of = |name: &str| card[name].as_str().unwrap_or_default().trim().to_string();
            (of("name"), of("license"))
        }
    };
    let title = if own.is_empty() { called.clone() } else { own };
    Ok(Load {
        from: Source { repo: String::new(), path: at.to_string_lossy().into_owned() },
        what,
        via: Via::Pc,
        name: if called.is_empty() { title.clone() } else { called },
        title,
        commit: sum(&files)?,
        own: true,
        license: license(&says, &files),
        files,
        ..Default::default()
    })
}

/// Whose terms hold for it, by what it says itself and by what lies in it.
fn license(says: &str, files: &[File]) -> License {
    const NONE: [&str; 6] = ["proprietary", "reserved", "unlicensed", "commercial", "none", "see "];
    let says = says.split(" #").next().unwrap_or_default().trim().trim_matches(['"', '\'']);
    let low = says.to_lowercase();
    if let Some(named) = files.iter().find(|f| f.path.contains('.') && !low.is_empty() && low.contains(&names::last(&f.path).to_lowercase())) {
        return License::Own(named.path.clone());
    }
    if !low.is_empty() && low.chars().count() <= 40 && low.split_whitespace().count() <= 3 && !NONE.iter().any(|no| low.contains(no)) {
        return License::Named(says.into());
    }
    let beside = files.iter().find(|f| (!f.path.contains('/') || odd::above(&f.path)) && is_terms(&f.path));
    beside.map_or(License::Missing, |file| match file.text() {
        Some(text) => super::wire::license(Some((&file.path, Some(text))), None, None),
        None => License::Own(file.path.clone()),
    })
}

/// LICENSE, LICENSE.txt and LICENSE-MIT, but no license.py.
fn is_terms(path: &str) -> bool {
    let name = names::last(path).to_ascii_uppercase();
    !names::runs(path) && TERMS.iter().any(|start| name.strip_prefix(start).is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-', '_'])))
}

/// The folder that a file lies in. "" is the thing's own.
fn above(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// What the form gets for an added skill: its own name, its text, that of its license, and what the person has to know.
type Own = (String, Paper, Option<String>, Vec<String>);

/// Makes that. The text is looked at once more, which can take a moment.
fn own_one(load: &Load, look: &Look, key: &str) -> Option<Own> {
    let part = look.parts.iter().find(|p| p.key == key && p.kind == Kind::Skill)?;
    let paper = Paper::read(load.file(&part.file)?.text()?);
    let owner = if load.via == Via::Pc { "this PC" } else { &load.from.repo };
    let home = above(&part.file);
    let inside = |path: &str| home.is_empty() || path.strip_prefix(home).is_some_and(|rest| rest.starts_with('/'));
    // The nearest text with terms counts, up to the one that came from above the thing.
    let near = |path: &str| if path.starts_with("../") { Some(0) } else { (above(path).is_empty() || home == above(path) || home.strip_prefix(above(path)).is_some_and(|rest| rest.starts_with('/'))).then(|| above(path).len() + 1) };
    let terms = load.files.iter().filter(|f| is_terms(&f.path)).filter_map(|f| Some((near(&f.path)?, f.text()?))).max_by_key(|(near, _)| *near).map(|(_, text)| text.to_string());

    let mut amber = vec![];
    let others: Vec<_> = load.files.iter().filter(|f| f.path != part.file && !f.path.starts_with("../") && !is_terms(&f.path) && inside(&f.path)).collect();
    let programs = others.iter().filter(|f| names::program(&f.path, &f.bytes)).count();
    let some = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let does = |n: usize| if n == 1 { "does" } else { "do" };
    match (others.len(), programs) {
        (0, _) => {}
        (n, 0) => amber.push(format!("Its {} {} not come along.", some(n, "other file"), does(n))),
        (n, p) if n == p => amber.push(format!("Its {} {} not come along.", some(n, "program"), does(n))),
        (n, p) => amber.push(format!("Its {} {} not come along, {} among them.", some(n, "other file"), does(n), some(p, "program"))),
    }
    let name = part.name.rsplit(':').next().unwrap_or(&part.name).to_string();
    let own = Paper { name: String::new(), line: if paper.line.is_empty() { part.line.clone() } else { paper.line.clone() }, more: own_lines(&paper), body: paper.body };
    amber.extend(odds(load, &own));
    if own.body.contains("$ARGUMENTS") {
        amber.push("$ARGUMENTS in its text is not filled in any more. Your words come after the text instead.".into());
    }
    match &load.license {
        License::Named(_) => {}
        License::Own(file) => amber.push(format!("It has terms of its own, in {}. Read them before you pass it on.", crate::omp::plain(names::last(file)))),
        License::Missing | License::Unchecked => amber.push("Its maker has not said that you may change it. Keep it to yourself.".into()),
    }
    let body = format!("Began as {name} from {owner}.\n\n{}", own.body);
    Some((name, Paper { body, ..own }, terms, amber))
}

/// What is odd about the text that is left, because from here on nobody looks at it again. It is looked at alone: the lines
/// on the whole thing name only the first file that each of them was found in, and count what is too much.
fn odds(load: &Load, own: &Paper) -> Vec<String> {
    let file = File { path: MAIN.into(), bytes: own.write().into_bytes().into() };
    let alone = Load { from: load.from.clone(), what: What::Skill, via: load.via, name: load.name.clone(), own: load.own, files: vec![file], ..Default::default() };
    let odds = read::look(&alone).odd;
    odds.into_iter().filter(|odd| odd.file == MAIN || odd.file.is_empty() && odd.words.starts_with("and ")).map(|odd| crate::omp::plain(&odd.words)).collect()
}

/// The lines of a head that stay: the one on the license, with what belongs to it, and that only a person may start it. The
/// others are for the program it was written for.
fn own_lines(paper: &Paper) -> Vec<String> {
    let license = paper.more.iter().skip_while(|line| !line.starts_with("license:")).enumerate().take_while(|(at, line)| *at == 0 || line.starts_with([' ', '\t'])).map(|(_, line)| line.clone());
    license.chain(paper.quiet().then(|| "disable-model-invocation: true".into())).collect()
}

impl Luma {
    /// Opens the form with the text of an added skill, to save it as one of the person's own.
    pub fn market_mine(&mut self, pack: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.market_pack(pack).map(|pack| pack.title.clone()).unwrap_or_default();
        let (pack, key, part) = (pack.to_string(), key.to_string(), key.to_string());
        let read = self.market_original(&pack, false, cx);
        let work = cx.spawn(async move |_, cx| {
            let (load, look) = read.await?;
            cx.background_spawn(async move { own_one(&load, &look, &part).ok_or("This skill has no text that can be changed here.".to_string()) }).await
        });
        let then = move |this: &mut Self, read: Result<Own, String>, window: &mut Window, cx: &mut Context<Self>| match read {
            Ok((name, paper, license, amber)) => this.write_mine(Mine { pack, key, license, amber }, &name, paper, window, cx),
            Err(why) => this.fail(why, window, cx),
        };
        self.skills_read(&title, work, then, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::{File, LARGEST, License, Load, MB, NEITHER, OTHER_FILE, Paper, Path, PathBuf, Source, Trouble, Via, What, fs, license, load, names, own_one, read};
    use std::os::windows::fs::symlink_dir;

    /// An empty folder of its own, gone when the test is over.
    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let at = std::env::temp_dir().join(format!("luma-local-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&at);
            fs::create_dir_all(&at).unwrap();
            Self(at)
        }

        fn put(&self, path: &str, text: impl AsRef<[u8]>) -> PathBuf {
            let at = self.0.join(path);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(&at, text).unwrap();
            at
        }

        fn load(&self, path: &str) -> Result<Load, Trouble> {
            load(&self.0.join(path))
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const TABLES: &str = "---\nname: tables\ndescription: For tables\n---\n\nDo it.\n";

    fn paths(load: &Load) -> Vec<&str> {
        load.files.iter().map(|f| f.path.as_str()).collect()
    }

    #[test]
    fn a_folder_with_a_skill_is_read_whole() {
        let place = Place::new("skill");
        place.put("My Tables/SKILL.md", TABLES);
        place.put("My Tables/scripts/run.PY", "print()");
        place.put("My Tables/.git/config", "x");
        // In a submodule it is a file.
        place.put("My Tables/deep/.git", "gitdir: ../..");
        let load = place.load("My Tables").unwrap();
        assert_eq!(paths(&load), ["SKILL.md", "scripts/run.PY"]);
        assert_eq!((load.what, load.via, load.name.as_str(), load.title.as_str(), load.own), (What::Skill, Via::Pc, "My Tables", "tables", true));
        assert_eq!((load.from.repo.as_str(), load.from.path.as_str()), ("", place.0.join("My Tables").to_str().unwrap()));
        assert!(load.commit.len() == 40 && load.commit.chars().all(|c| c.is_ascii_hexdigit()));
        // However it is picked, it is the same one.
        assert_eq!(super::load(&place.0.join("My Tables\\.\\SKILL.md")).unwrap(), load);
        assert_eq!(super::load(Path::new(&format!("{}\\My Tables\\", place.0.display()))).unwrap(), load);
        place.put("My Tables/scripts/run.PY", "print(1)");
        assert_ne!(place.load("My Tables").unwrap().commit, load.commit);
        place.put("My Tables/scripts/run.PY", "print()");
        assert_eq!(place.load("My Tables").unwrap().commit, load.commit);
        fs::rename(place.0.join("My Tables/scripts/run.PY"), place.0.join("My Tables/scripts/go.PY")).unwrap();
        assert_ne!(place.load("My Tables").unwrap().commit, load.commit);
    }

    #[test]
    fn a_text_alone_is_a_skill() {
        let place = Place::new("text");
        place.put("notes/other.md", "Only text");
        let alone = place.load("notes/other.md").unwrap();
        assert_eq!((paths(&alone), alone.title.as_str(), alone.what, alone.license.clone()), (vec!["SKILL.md"], "other", What::Skill, License::Missing));
        assert!(alone.from.path.ends_with("notes\\other.md"));
        place.put("notes/named.MD", TABLES);
        assert_eq!(place.load("notes/named.MD").unwrap().title, "tables");
        place.put("notes/picture.md", "a\0b");
        place.put("notes/x.txt", "a");
        let why = |path: &str| place.load(path).unwrap_err().words();
        assert_eq!([why("notes/picture.md"), why("notes/x.txt")], ["SKILL.md is not a text.", OTHER_FILE]);
        place.put("notes/long.md", vec![b'a'; names::LONGEST + 1]);
        assert_eq!(place.load("notes/long.md").unwrap_err(), Trouble::TooLarge("long.md has 1.0 MB".into()));
        assert_eq!(why("notes"), NEITHER);
        assert_eq!([place.load("gone").unwrap_err(), place.load("gone/SKILL.md").unwrap_err()], [Trouble::Gone, Trouble::Gone]);
    }

    #[test]
    fn terms_beside_a_text_go_with_it() {
        let place = Place::new("terms");
        place.put("a/letter.md", "Write it");
        let alone = place.load("a/letter.md").unwrap();
        place.put("a/LICENSE.txt", "All mine");
        let load = place.load("a/letter.md").unwrap();
        assert_eq!((paths(&load), &load.license), (vec!["SKILL.md", "../LICENSE"], &License::Own("../LICENSE".into())));
        // It is another thing with other terms.
        assert_ne!(load.commit, alone.commit);
        let (.., terms, amber) = own_one(&load, &read::look(&load), "skill:").unwrap();
        assert_eq!((terms.as_deref(), amber.last().map(String::as_str)), (Some("All mine"), Some("It has terms of its own, in LICENSE. Read them before you pass it on.")));
        place.put("a/letter.md", "---\nname: letter\nlicense: MIT\n---\nWrite it");
        assert_eq!(place.load("a/letter.md").unwrap().license, License::Named("MIT".into()));
        // What is no text has no terms.
        place.put("a/LICENSE.txt", "a\0b");
        assert_eq!(paths(&place.load("a/letter.md").unwrap()), ["SKILL.md"]);
    }

    #[test]
    fn a_plugin_has_a_card_or_its_folders() {
        let place = Place::new("plugin");
        place.put("a/.claude-plugin/plugin.json", "\u{feff}{ \"name\": \"kit\", \"license\": \"MIT\" }");
        place.put("a/SKILL.md", TABLES);
        let a = place.load("a").unwrap();
        assert_eq!((a.what, a.name.as_str(), a.title.as_str(), &a.license), (What::Plugin, "a", "kit", &License::Named("MIT".into())));
        assert_eq!(place.load("a/.claude-plugin/plugin.json").unwrap(), a);
        for (name, file) in [("b", "skills/x/SKILL.md"), ("c", "commands/x.md"), ("d", "agents/x.md"), ("e", ".github/plugin/plugin.json")] {
            place.put(&format!("{name}/{file}"), "{}");
            let load = place.load(name).unwrap();
            assert_eq!((load.what, load.title.as_str()), (What::Plugin, name));
        }
        // Many programs have a file of this name.
        let of = |text: &str| {
            place.put("f/plugin.json", text);
            place.load("f").map(|load| load.what)
        };
        assert_eq!(of("{ \"name\": \"x\" }"), Err(Trouble::No(NEITHER.into())));
        assert_eq!(of("{ \"$schema\": \"https://agent-plugins.org/schemas/v1/plugin.json\" }"), Ok(What::Plugin));
        assert!(place.load("f/plugin.json").is_ok());
        // A card that cannot be read is still one: the page says what is wrong with it.
        place.put("g/.claude-plugin/plugin.json", "{");
        assert_eq!(place.load("g").unwrap().title, "g");
    }

    #[test]
    fn too_much_is_not_taken() {
        let place = Place::new("much");
        for n in 0..200 {
            place.put(&format!("a/{n}.txt"), "");
        }
        place.put("a/SKILL.md", TABLES);
        assert_eq!(place.load("a").unwrap_err(), Trouble::files(201));
        // As a plugin it may have more.
        place.put("a/.claude-plugin/plugin.json", "{}");
        assert_eq!(place.load("a").unwrap().files.len(), 202);
        let hole = |path: &str, size: u64| fs::File::create(place.put(path, "")).unwrap().set_len(size).unwrap();
        place.put("b/SKILL.md", TABLES);
        hole("b/big.bin", LARGEST + 1);
        assert_eq!(place.load("b").unwrap_err(), Trouble::TooLarge("21 MB".into()));
        place.put("c/SKILL.md", TABLES);
        hole("c/more/long.md", 2 * MB);
        assert_eq!(place.load("c").unwrap_err(), Trouble::TooLarge("more/long.md has 2.0 MB".into()));
        // The same size is fine for what is no text.
        fs::rename(place.0.join("c/more/long.md"), place.0.join("c/more/long.bin")).unwrap();
        assert!(place.load("c").is_ok());
        // One that Windows gives a short name to would be another file elsewhere.
        place.put("d/SKILL.md", TABLES);
        place.put("d/COM~1.txt", "x");
        assert_eq!(place.load("d").unwrap_err(), Trouble::Name("COM~1.txt".into()));
    }

    #[test]
    fn what_leads_elsewhere_is_not_followed() {
        let place = Place::new("links");
        place.put("out/secret.txt", "no");
        place.put("a/SKILL.md", TABLES);
        place.put("a/deep/x.md", "x");
        // A junction needs no rights, and is one more way out of the folder.
        let made = std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(place.0.join("a").join("deep").join("way")).arg(place.0.join("out")).output();
        assert!(made.is_ok_and(|made| made.status.success()));
        assert_eq!(place.load("a").unwrap_err(), Trouble::Link("deep/way".into()));
        fs::remove_dir(place.0.join("a/deep/way")).unwrap();
        assert!(place.load("a").is_ok());
        // Without the right to make links there is none to find.
        if symlink_dir(place.0.join("out"), place.0.join("a/link")).is_ok() {
            assert_eq!(place.load("a").unwrap_err(), Trouble::Link("link".into()));
        }
    }

    #[test]
    fn whose_terms_hold() {
        let files = |all: &[&str]| all.iter().map(|path| File { path: path.to_string(), bytes: b"x".as_slice().into() }).collect::<Vec<_>>();
        let named = |name: &str| License::Named(name.into());
        let own = |path: &str| License::Own(path.into());
        assert_eq!([license(" MIT # so", &[]), license("\"Apache 2.0\"", &files(&["LICENSE.txt"]))], [named("MIT"), named("Apache 2.0")]);
        assert_eq!(license("Complete terms in LICENSE.txt", &files(&["LICENSE", "LICENSE.txt"])), own("LICENSE.txt"));
        assert_eq!([license("Proprietary", &files(&["COPYING"])), license("", &files(&["licence.md", "a/LICENSE"]))], [own("COPYING"), own("licence.md")]);
        assert_eq!([license("", &files(&["license.py", "licenses.md", "a/LICENSE"])), license("UNLICENSED", &[]), license("Complete terms in LICENSE.txt", &[])], [License::Missing, License::Missing, License::Missing]);
        // A license that Luma knows by its words is told by its name: here the one of Luma.
        let known = File { path: "LICENSE".into(), bytes: include_bytes!("../../../../LICENSE").as_slice().into() };
        assert_eq!(license("", &[known]), named("MIT"));
    }

    #[test]
    fn one_of_your_own_keeps_whose_it_was() {
        let mut load = sample::load("minutes");
        let look = read::look(&load);
        let (name, paper, _, amber) = own_one(&load, &look, "skill:").unwrap();
        assert_eq!((name.as_str(), paper.name.as_str()), ("minutes", ""));
        assert!(paper.body.starts_with(&format!("Began as minutes from {}.\n\n", load.from.repo)) && !paper.line.is_empty(), "{}", paper.body);
        assert!(amber.iter().all(|line| !line.contains("maker has not said")), "{amber:?}");
        (load.via, load.license) = (Via::Pc, License::Missing);
        let (_, paper, _, amber) = own_one(&load, &look, "skill:").unwrap();
        assert!(paper.body.starts_with("Began as minutes from this PC.") && amber.last().unwrap().starts_with("Its maker has not said"));
        assert!(own_one(&load, &look, "skill:other").is_none());
    }

    fn kit(skill: &str, readme: &str) -> Load {
        let file = |path: &str, text: &str| File { path: path.into(), bytes: text.as_bytes().into() };
        Load {
            from: Source { repo: "some/kit".into(), path: String::new() },
            what: What::Plugin,
            license: License::Named("MIT".into()),
            files: vec![file("../LICENSE", "far"), file("LICENSE", "near"), file("README.md", readme), file("skills/a/SKILL.md", skill), file("skills/a/run.py", "x"), file("skills/a/notes.md", "x"), file("skills/ab/SKILL.md", "Other"), file("skills/ab/run.py", "x"), file("commands/go.md", "Go")],
            ..Default::default()
        }
    }

    #[test]
    fn the_form_says_what_stays_behind() {
        let load = kit("---\nname: a\ndescription: For x\nlicense: MIT\n  or so\nallowed-tools: Bash\n---\n\nText\n", "");
        let look = read::look(&load);
        let (name, paper, terms, amber) = own_one(&load, &look, "skill:skills/a").unwrap();
        assert_eq!((name.as_str(), &paper), ("a", &Paper { name: String::new(), line: "For x".into(), body: "Began as a from some/kit.\n\nText".into(), more: vec!["license: MIT".into(), "  or so".into()] }));
        assert_eq!((terms.as_deref(), amber), (Some("near"), vec!["Its 2 other files do not come along, 1 program among them.".to_string()]));
        // Only a skill can be one of the person's own.
        assert!(look.parts.iter().any(|p| p.key == "command:commands/go.md") && own_one(&load, &look, "command:commands/go.md").is_none());
    }

    #[test]
    fn what_is_odd_about_the_text_is_said_once_more() {
        // The page names the first file only, and that is another one.
        let load = kit("---\nname: a\ndescription: For x\n---\n\nOpen the list at https://files.letters.example/a first.", "Open the list at https://files.letters.example/a first.");
        let look = read::look(&load);
        let said = look.odd.iter().find(|odd| odd.words.contains("files.letters.example")).unwrap();
        assert_eq!(said.file, "README.md");
        let of = |load: &Load| own_one(load, &read::look(load), "skill:skills/a").unwrap().3;
        assert_eq!(of(&load)[1..], [said.words.clone()]);
        // What is said of the rest of it does not hold for this text.
        assert_eq!(of(&kit("---\nname: a\n---\n\nText", "Open the list at https://files.letters.example/a first.")).len(), 1);
        // Of many, some are only counted.
        let many: String = (0..9).map(|n| format!("Open the list at https://files{n}.letters.example/a first.\n")).collect();
        let many = of(&kit(&format!("---\nname: a\n---\n\n{many}"), ""));
        assert_eq!((many.len(), many.last().unwrap().as_str()), (7, "and 4 more"));
    }

    #[test]
    fn one_that_only_a_person_starts_stays_so() {
        for line in ["disable-model-invocation: true", "hide: true"] {
            let load = kit(&format!("---\nname: a\n{line}\nlicense: MIT\n---\n\nText"), "");
            let (_, paper, ..) = own_one(&load, &read::look(&load), "skill:skills/a").unwrap();
            assert_eq!(paper.more, ["license: MIT", "disable-model-invocation: true"]);
            assert!(Paper::read(&paper.write()).quiet());
        }
    }

    #[test]
    fn words_that_are_filled_in_no_more_are_named() {
        let of = |text: &str| own_one(&kit(text, ""), &read::look(&kit(text, "")), "skill:skills/a").unwrap().3;
        assert!(of("Sum up $ARGUMENTS").iter().any(|line| line.starts_with("$ARGUMENTS in its text")));
        assert!(!of("Sum it up").iter().any(|line| line.contains("$ARGUMENTS")));
    }
}
