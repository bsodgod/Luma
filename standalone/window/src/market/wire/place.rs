//! Which files of a repository belong to a thing: its folder, what it is, and how much it may be.

use crate::market::{Entry, Stuff, Trouble, Via, Want, What, names};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The cards that make a folder a plugin.
const CARDS: [&str; 5] = [".claude-plugin/plugin.json", ".codex-plugin/plugin.json", ".cursor-plugin/plugin.json", ".github/plugin/plugin.json", ".plugin/plugin.json"];
const SKILL: &str = "SKILL.md";
/// In bytes, as Windows and GitHub show them to a person.
const MB: u64 = 1_000_000;
/// The heads of so many skills are read to find one by its name.
const HEADS: usize = 40;

/// The files of a repository at one version.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub commit: String,
    /// GitHub ended the list before its end.
    pub cut: bool,
    /// The repository has another name now.
    pub moved: bool,
    pub entries: Vec<Entry>,
}

impl Tree {
    /// From what `fetch.mjs` says, which is also what is kept on the disk.
    pub fn read(said: &Value) -> Option<Self> {
        let entry = |e: &Value| Some(Entry { path: e[0].as_str()?.into(), mode: e[1].as_str()?.into(), sha: e[2].as_str()?.into(), size: e[3].as_u64()? });
        Some(Self { commit: said["commit"].as_str()?.into(), cut: said["cut"].as_bool()?, moved: said["moved"].as_bool()?, entries: said["entries"].as_array()?.iter().map(entry).collect::<Option<_>>()? })
    }

    /// The files in a folder, by their paths in it.
    pub fn inside(&self, folder: &str) -> Vec<Entry> {
        self.entries.iter().filter_map(|e| Some(Entry { path: below(&e.path, folder)?.into(), ..e.clone() })).collect()
    }
}

/// The rest of a path that lies in this folder. "" is the root.
pub fn below<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    if folder.is_empty() { Some(path) } else { path.strip_prefix(folder)?.strip_prefix('/') }
}

/// The path of a file in this folder.
pub fn join(folder: &str, path: &str) -> String {
    if folder.is_empty() { path.into() } else { format!("{folder}/{path}") }
}

/// The folders that a path lies in, from the nearest up to the root.
pub fn above(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(path), |path| (!path.is_empty()).then(|| path.rsplit_once('/').map_or("", |(folder, _)| folder))).skip(1)
}

pub fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What the name of a file says about the folder it lies in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign<'a> {
    Skill(&'a str),
    Plugin(&'a str),
}

pub fn sign(path: &str) -> Option<Sign<'_>> {
    let above = |name: &str| {
        let (head, tail) = path.split_at_checked(path.len().checked_sub(name.len())?)?;
        if !tail.eq_ignore_ascii_case(name) { None } else if head.is_empty() { Some("") } else { head.strip_suffix('/') }
    };
    let card = || CARDS.iter().find_map(|card| above(card)).or_else(|| (path == "plugin.json").then_some(""));
    above(SKILL).map(Sign::Skill).or_else(|| card().map(Sign::Plugin))
}

/// All folders that are a skill or a plugin by a file in them, and those that a marketplace file lists.
fn signed(entries: &[Entry], listed: &BTreeSet<String>) -> BTreeMap<String, What> {
    let mut all: BTreeMap<String, What> = BTreeMap::new();
    for entry in entries {
        match sign(&entry.path) {
            Some(Sign::Skill(folder)) => drop(all.entry(folder.into()).or_insert(What::Skill)),
            Some(Sign::Plugin(folder)) => drop(all.insert(folder.into(), What::Plugin)),
            None => {}
        }
    }
    all.extend(listed.iter().map(|folder| (folder.clone(), What::Plugin)));
    all
}

/// Whether what lies in this folder belongs to one of the others above it. A skill in the root does not take in the others.
fn taken(folder: &str, all: &BTreeMap<String, What>) -> bool {
    above(folder).any(|other| all.get(other).is_some_and(|what| *what == What::Plugin || !other.is_empty()))
}

/// Which folder is meant.
#[derive(Debug, PartialEq)]
pub enum Place {
    One(String),
    Many(Vec<(String, What)>),
    /// No folder is called like the skill. It stands in the head of one of these files, or nowhere.
    Heads(Vec<Entry>),
}

/// Finds what somebody wants. What a marketplace file lists (`listed`) stands for itself also in a plugin.
pub fn place(entries: &[Entry], want: &Want, listed: &BTreeSet<String>) -> Result<Place, Trouble> {
    let mut all = signed(entries, listed);
    let mut around = String::new();
    // An address can lead to a file or a folder in the thing.
    let mut holds = None;
    if let Some(path) = &want.path {
        around = if entries.iter().any(|e| e.path == *path) { path.clone() } else { written(entries, path).ok_or(Trouble::Gone)? };
        // Luma and its lists name the folder itself, also if nothing in it says what it is.
        if want.what.is_some() || !matches!(want.via, Via::Pasted | Via::Search) || all.contains_key(&around) {
            return Ok(Place::One(around));
        }
        holds = above(&around).find(|folder| all.contains_key(*folder)).map(String::from);
        all.retain(|folder, _| below(folder, &around).is_some());
    }
    if let Some(name) = &want.skill {
        // Also those in a plugin: skills.sh lists them one by one.
        let skill = |e: &Entry| if let Some(Sign::Skill(folder)) = sign(&e.path) { below(folder, &around).map(|_| folder.to_string()) } else { None };
        let mut skills: Vec<_> = entries.iter().filter_map(|e| Some((skill(e)?, e))).collect();
        skills.sort_by_key(|(folder, _)| (folder.matches('/').count(), folder.clone()));
        let called = |folder: &str| last(if folder.is_empty() { &want.repo } else { folder }).eq_ignore_ascii_case(name);
        return match (skills.iter().find(|(folder, _)| called(folder)), skills.as_slice()) {
            (Some((folder, _)), _) | (None, [(folder, _)]) => Ok(Place::One(folder.clone())),
            (None, []) => Err(Trouble::Gone),
            _ => Ok(Place::Heads(skills.into_iter().take(HEADS).map(|(_, e)| e.clone()).collect())),
        };
    }
    let mut there: Vec<_> = all.iter().filter(|(folder, _)| listed.contains(*folder) || !taken(folder, &all)).map(|(folder, what)| (folder.clone(), *what)).collect();
    match there.len() {
        0 => holds.map(Place::One).ok_or_else(|| Trouble::No("There is no skill or plugin in it.".into())),
        1 => Ok(Place::One(there.remove(0).0)),
        _ => Ok(Place::Many(there)),
    }
}

/// Those of the folders in a marketplace file that a plugin lies in. A file that names the whole repository, as that of
/// anthropics/skills does, often only means the skills there, and those stand for themselves.
pub fn there<'a>(entries: &[Entry], folders: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
    let real: HashSet<&str> = entries.iter().flat_map(|e| above(&e.path)).collect();
    let whole = kind(entries) == What::Plugin || !entries.iter().any(|e| matches!(sign(&e.path), Some(Sign::Skill(_))));
    folders.filter(|folder| real.contains(folder) && (whole || !folder.is_empty())).map(String::from).collect()
}

/// A folder in the letters that the repository has for it. The right size of the letters goes first.
fn written(entries: &[Entry], folder: &str) -> Option<String> {
    let same = |e: &Entry| Some(e.path.get(..folder.len())?.to_string()).filter(|head| e.path[head.len()..].starts_with('/') && head.eq_ignore_ascii_case(folder));
    match folder {
        "" => Some(String::new()),
        _ if entries.iter().any(|e| below(&e.path, folder).is_some()) => Some(folder.into()),
        _ => entries.iter().find_map(same),
    }
}

/// What a folder with these files is.
pub fn kind(inside: &[Entry]) -> What {
    let has = |start: &str| inside.iter().any(|e| e.path.starts_with(start));
    let card = inside.iter().any(|e| sign(&e.path) == Some(Sign::Plugin("")));
    let parts = has("skills/") && (has("commands/") || has("agents/") || inside.iter().any(|e| e.path == ".mcp.json"));
    if card || parts { What::Plugin } else { What::Skill }
}

/// Whether Windows can have these files, and Luma takes so many.
pub fn fits(inside: &[Entry], what: What) -> Result<(), Trouble> {
    names::refuse(inside)?;
    if inside.len() > if what == What::Skill { 200 } else { 1000 } {
        return Err(Trouble::files(inside.len()));
    }
    let all: u64 = inside.iter().map(|e| e.size).sum();
    if all > 20 * MB {
        return Err(Trouble::TooLarge(format!("{} MB", all.div_ceil(MB))));
    }
    match inside.iter().find(|e| e.size > MB && names::stuff(&e.path, &[]) == Stuff::Text) {
        Some(e) => Err(Trouble::TooLarge(format!("{} has {:.1} MB", e.path, e.size as f64 / MB as f64))),
        None => Ok(()),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn list(paths: &[&str]) -> Vec<Entry> {
        paths.iter().map(|path| Entry { path: path.to_string(), mode: "100644".into(), sha: String::new(), size: 10 }).collect()
    }

    fn found(paths: &[&str], path: Option<&str>, skill: Option<&str>) -> String {
        let want = Want { repo: "a/tools".into(), path: path.map(String::from), skill: skill.map(String::from), ..Default::default() };
        match place(&list(paths), &want, &BTreeSet::new()) {
            Ok(Place::One(folder)) => format!("/{folder}"),
            Ok(Place::Many(all)) => all.into_iter().map(|(folder, _)| folder).collect::<Vec<_>>().join(" "),
            Ok(Place::Heads(all)) => format!("? {}", all.into_iter().map(|e| e.path).collect::<Vec<_>>().join(" ")),
            Err(Trouble::Gone) => "gone".into(),
            Err(why) => why.words(),
        }
    }

    #[test]
    fn a_name_says_what_a_folder_is() {
        assert_eq!(sign("skills/x/SKILL.md"), Some(Sign::Skill("skills/x")));
        assert_eq!([sign("skill.md"), sign("a/.github/plugin/plugin.json"), sign("plugin.json")], [Some(Sign::Skill("")), Some(Sign::Plugin("a")), Some(Sign::Plugin(""))]);
        assert_eq!([sign("a/MYSKILL.md"), sign("a/plugin.json"), sign("a/x.claude-plugin/plugin.json"), sign("ü"), sign("")], [None; 5]);
    }

    #[test]
    fn the_folder_is_found_by_its_path_or_its_name() {
        let all = ["LICENSE", "skills/minutes/SKILL.md", "skills/minutes/more/skill.md", "skills/Pdf/SKILL.md", "skills/Pdf/scripts/a.py", "kit/.claude-plugin/plugin.json", "kit/skills/draft/SKILL.md", "docs/a.md"];
        assert_eq!(found(&all, None, None), "kit skills/Pdf skills/minutes");
        assert_eq!([found(&all, Some("skills/Pdf"), None), found(&all, Some("Skills/pdf"), None), found(&all, Some("kit"), None)], ["/skills/Pdf", "/skills/Pdf", "/kit"]);
        // A folder above several, and one that is not there or has nothing.
        assert_eq!([found(&all, Some("skills"), None), found(&all, Some("skills"), Some("pdf")), found(&all, Some("skills/none"), None)], ["skills/Pdf skills/minutes", "/skills/Pdf", "gone"]);
        assert_eq!([found(&all, Some("docs"), None), found(&all, Some("docs/a.md"), None)], ["There is no skill or plugin in it."; 2]);
        // One that lies in a plugin or in another skill, and a folder or a file of a thing.
        assert_eq!([found(&all, Some("kit/skills/draft"), None), found(&all, Some("skills/minutes/more"), None), found(&all, Some("kit/skills"), None)], ["/kit/skills/draft", "/skills/minutes/more", "/kit/skills/draft"]);
        assert_eq!([found(&all, Some("skills/Pdf/scripts"), None), found(&all, Some("skills/Pdf/scripts/a.py"), None), found(&all, Some("kit/.claude-plugin"), None)], ["/skills/Pdf", "/skills/Pdf", "/kit"]);
        // By its name, also in a plugin. If nothing fits, the heads may know it.
        assert_eq!([found(&all, None, Some("MINUTES")), found(&all, None, Some("draft"))], ["/skills/minutes", "/kit/skills/draft"]);
        assert_eq!(found(&all, None, Some("other")), "? skills/Pdf/SKILL.md skills/minutes/SKILL.md kit/skills/draft/SKILL.md skills/minutes/more/skill.md");
        assert_eq!([found(&["skills/one/SKILL.md"], None, Some("other")), found(&["a.md"], None, Some("other"))], ["/skills/one", "gone"]);
        // The root is a folder too, and is called like the repository.
        assert_eq!([found(&["SKILL.md", "a.md"], None, None), found(&["SKILL.md", "x/SKILL.md"], None, Some("tools")), found(&["SKILL.md", "x/SKILL.md"], None, None)], ["/", "/", " x"]);
        assert_eq!(found(&["SKILL.md", "x/SKILL.md"], Some(""), None), "/");
        // Of two with the same name it is the one nearer to the root.
        assert_eq!(found(&[".x/skills/a/SKILL.md", "skills/a/SKILL.md"], None, Some("a")), "/skills/a");
        // A plugin in the root has all below it, but not what a marketplace file lists by itself.
        let kit = list(&[".claude-plugin/plugin.json", "skills/a/SKILL.md", "more/b/readme.md"]);
        let listing = |all: &[&str]| place(&kit, &Want { repo: "a/b".into(), ..Default::default() }, &all.iter().map(|f| f.to_string()).collect());
        assert_eq!(listing(&[]), Ok(Place::One(String::new())));
        assert_eq!(listing(&["more/b"]), Ok(Place::Many(vec![(String::new(), What::Plugin), ("more/b".into(), What::Plugin)])));
    }

    #[test]
    fn a_marketplace_file_for_the_whole_repository_means_what_lies_in_it() {
        let of = |paths: &[&str]| there(&list(paths), ["", "kit", "none"].into_iter()).into_iter().collect::<Vec<_>>();
        assert_eq!(of(&["skills/a/SKILL.md", "skills/b/SKILL.md", "kit/c.md"]), ["kit"]);
        // Here it is one plugin: by its card, by its parts, or because there is nothing else.
        assert_eq!([of(&[".claude-plugin/plugin.json", "skills/a/SKILL.md"]), of(&["skills/a/SKILL.md", "commands/b.md"]), of(&["commands/b.md"])], [[""], [""], [""]]);
    }

    #[test]
    fn a_huge_repository_takes_no_time() {
        let paths: Vec<_> = (0..40_000).map(|i| format!("a{}/b{i}/SKILL.md", i % 100)).collect();
        let (all, begun) = (list(&paths.iter().map(String::as_str).collect::<Vec<_>>()), std::time::Instant::now());
        let folders: Vec<_> = (0..60_000).map(|i| format!("z{i}")).collect();
        let listed = there(&all, folders.iter().map(String::as_str));
        assert!(matches!(place(&all, &Want { repo: "a/b".into(), ..Default::default() }, &listed), Ok(Place::Many(all)) if all.len() == 40_000));
        assert!(begun.elapsed().as_secs() < 5, "{:?}", begun.elapsed());
    }

    #[test]
    fn what_luma_names_is_taken_as_it_is() {
        let want = Want { repo: "a/b".into(), path: Some("kit".into()), via: Via::List, ..Default::default() };
        assert_eq!(place(&list(&["kit/write-out/SKILL.md", "kit/other/SKILL.md"]), &want, &BTreeSet::new()), Ok(Place::One("kit".into())));
    }

    #[test]
    fn a_plugin_is_told_from_a_skill() {
        let kind = |paths: &[&str]| kind(&list(paths));
        assert_eq!([kind(&["SKILL.md"]), kind(&["SKILL.md", "agents/a.md"]), kind(&["skills/a/SKILL.md"])], [What::Skill; 3]);
        assert_eq!([kind(&[".codex-plugin/plugin.json"]), kind(&["plugin.json"]), kind(&["skills/a/SKILL.md", "commands/b.md"]), kind(&["skills/a/SKILL.md", ".mcp.json"])], [What::Plugin; 4]);
    }

    #[test]
    fn too_much_is_said_with_its_size() {
        let sized = |sizes: &[(&str, u64)]| sizes.iter().map(|(path, size)| Entry { size: *size, ..list(&[path]).remove(0) }).collect::<Vec<_>>();
        let many = |n: usize| list(&(0..n).map(|i| format!("{i}.md")).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!([fits(&many(200), What::Skill), fits(&many(1000), What::Plugin)], [Ok(()), Ok(())]);
        assert_eq!([fits(&many(201), What::Skill), fits(&many(12_000), What::Plugin)], [Err(Trouble::files(201)), Err(Trouble::files(12_000))]);
        assert_eq!(fits(&sized(&[("a.png", 33_100_000)]), What::Skill), Err(Trouble::TooLarge("34 MB".into())));
        assert_eq!(fits(&sized(&[("a.png", 5_000_000), ("in/book.txt", 1_400_000)]), What::Skill), Err(Trouble::TooLarge("in/book.txt has 1.4 MB".into())));
        assert_eq!(fits(&sized(&[("a.png", 5_000_000), ("book.txt", 1_000_000)]), What::Skill), Ok(()));
    }

    #[test]
    fn a_name_that_windows_cannot_have_is_refused_here() {
        let link = Entry { mode: "120000".into(), ..list(&["here.md"]).remove(0) };
        for bad in [list(&["SKILL.md", "CON.md"]), list(&["A.md", "a.md"]), list(&["up/../x.md"]), vec![link]] {
            assert_eq!(fits(&bad, What::Skill), names::refuse(&bad), "{bad:?}");
        }
    }
}
