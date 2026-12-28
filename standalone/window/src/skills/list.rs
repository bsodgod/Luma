//! Which skills there are: what OMP finds, what it leaves out without a word, and what only lies in the open folder.

use super::files::{self, Paper};
use crate::hub;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// Where programs look for skills in a project. Chats get none of these.
const HERE: [&str; 6] = [".omp/skills", ".claude/skills", ".codex/skills", ".agents/skills", ".agent/skills", ".opencode/skills"];

/// When a skill is used. A later one is the stricter one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum When {
    #[default]
    Fits,
    Asked,
    Off,
}

impl When {
    pub const ALL: [Self; 3] = [Self::Fits, Self::Asked, Self::Off];

    pub fn name(self) -> &'static str {
        match self {
            Self::Fits => "When it fits",
            Self::Asked => "Only when I say so",
            Self::Off => "Off",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Fits => "fits",
            Self::Asked => "asked",
            Self::Off => "off",
        }
    }
}

/// What the person chose, by the names OMP gives.
pub type Wishes = BTreeMap<String, When>;

/// Who keeps a skill, in the order of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum From {
    Own,
    Shared,
    Package,
    Plugin,
    Learned,
    Other,
    /// It lies in the open folder, so no chat gets it.
    Here,
}

impl From {
    /// By what OMP calls it. Extensions, and what a project brings, do not reach Luma's chats.
    fn of(source: &str) -> Option<Self> {
        let (by, level) = source.split_once(':').unwrap_or((source, "user"));
        (level != "project").then_some(())?;
        Some(match by {
            "omp-plugins" | "opencode" => return None,
            "native" => Self::Own,
            "agents" => Self::Shared,
            "skillshare" => Self::Package,
            "claude-plugins" | "agent-plugins" => Self::Plugin,
            "omp-managed" => Self::Learned,
            _ => Self::Other,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Own => "Yours",
            Self::Shared => "Shared with other programs",
            Self::Package => "From OMP packages",
            Self::Plugin => "From plugins",
            Self::Learned => "Learned by OMP",
            Self::Other => "From other places",
            Self::Here => "In this folder, not used",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    /// The name chats know it by. The second one of a name has its place in front: `agents/tables`.
    pub name: String,
    /// When to use it.
    pub line: String,
    pub file: PathBuf,
    pub from: From,
    /// What holds as long as the person chose nothing in Luma.
    pub usual: When,
    /// It cannot be more than this: it says itself that it is only for those who ask, or OMP leaves it out.
    pub least: When,
    /// Tokens of its name and line, which every chat gets, and of the whole text.
    pub size: (u64, u64),
    /// What keeps it from being used, and what to do about it.
    pub problem: String,
}

impl Skill {
    /// The name without its place, if it has one in front.
    pub fn bare(&self) -> Option<&str> {
        self.name.split_once('/').map(|(_, bare)| bare)
    }

    fn new(name: &str, line: &str, file: PathBuf, from: From) -> Self {
        // One that is too long to show costs all the more.
        let read = files::text(&file).map_or_else(|_| file.metadata().map_or(0, |m| m.len().div_ceil(4)), |text| tokens(&text));
        // Its line in the list a chat gets has a few marks around it.
        Self { size: (tokens(name) + tokens(line) + 1, read), name: name.into(), line: line.into(), file, from, usual: When::Fits, least: When::Fits, problem: String::new() }
    }
}

/// About as many tokens as a text has.
pub fn tokens(text: &str) -> u64 {
    text.chars().count().div_ceil(4) as u64
}

/// The person's own lists in OMP's settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lists {
    pub ignored: Vec<String>,
    pub manual: Vec<String>,
}

impl Lists {
    pub fn read(omp: &Path) -> Result<Self, String> {
        let list = |name: &str| Ok::<_, String>(hub::setting(omp, name)?.as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect());
        Ok(Self { ignored: list("skills.ignoredSkills")?, manual: list("skills.manualSkills")? })
    }
}

/// What OMP is told for a chat: the person's own lists, with what they chose here. A list of this file takes the place
/// of theirs. What a project brings along stays out, for which `guard.mjs` sees too: only a person takes a skill over.
pub fn overlay(wishes: &Wishes, lists: &Lists) -> Value {
    // OMP reads the names as patterns.
    let exact = |name: &str| name.chars().fold(String::new(), |all, c| if "\\*?[]{}!()@+|".contains(c) { all + "\\" + &c.to_string() } else { all + &c.to_string() });
    let with = |theirs: &[String], what: When| {
        let kept = theirs.iter().filter(|name| wishes.get(*name).is_none_or(|w| *w >= what)).cloned();
        let more = wishes.iter().filter(|(_, w)| **w == what).map(|(name, _)| exact(name));
        let mut seen = HashSet::new();
        kept.chain(more).filter(|name| seen.insert(name.clone())).collect::<Vec<_>>()
    };
    json!({ "skills": {
        "ignoredSkills": with(&lists.ignored, When::Off), "manualSkills": with(&lists.manual, When::Asked),
        "enableClaudeProject": false, "enableAgentsProject": false,
        // OMP would put its own text in the place of a message with `/skill:` anywhere in it.
        "enableSkillCommands": false,
    } })
}

/// What `omp skill list --json` says.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Said {
    skills: Vec<Told>,
    warnings: Vec<Warning>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Told {
    name: String,
    description: String,
    file_path: PathBuf,
    source: String,
    hide: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Warning {
    skill_path: PathBuf,
    message: String,
}

/// All that the page shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    pub all: Vec<Skill>,
    /// Extensions of the person's OMP, which are programs and do not run in Luma.
    pub unused: usize,
}

/// Reads OMP's answer, and adds what lies on the person's shelf but is not in it.
fn sorted(said: &[u8], lists: &Lists, own: &Path) -> Result<Vec<Skill>, String> {
    // An empty list would pass for one of all fields, too.
    let said = hub::json(said).ok().filter(Value::is_object).and_then(|v| serde_json::from_value::<Said>(v).ok()).ok_or("OMP's list of skills cannot be read.")?;
    let mut all: Vec<_> = said.skills.iter().filter(|t| !t.name.trim().is_empty()).filter_map(|t| Some((t, From::of(&t.source)?))).map(|(t, from)| {
        let listed = lists.manual.contains(&t.name);
        let usual = if t.hide { When::Asked } else { When::Fits };
        Skill { usual, least: if listed { When::Fits } else { usual }, ..Skill::new(&t.name, &t.description, t.file_path.clone(), from) }
    }).collect();
    let known: HashSet<_> = all.iter().map(|s| s.file.clone()).collect();
    for (file, paper) in files::shelf(own).into_iter().filter(|(file, _)| !known.contains(file)) {
        let name = Some(paper.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| file.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into());
        let mut skill = Skill { usual: When::Off, ..Skill::new(&name, &paper.line, file, From::Own) };
        if !lists.ignored.contains(&name) {
            let warning = said.warnings.iter().find(|w| !w.message.is_empty() && (w.skill_path == skill.file || w.message.contains(&*skill.file.to_string_lossy())));
            skill.least = When::Off;
            skill.problem = missing(&paper, warning.map(|w| w.message.as_str()), &skill.file);
        }
        all.push(skill);
    }
    let names: HashSet<_> = all.iter().filter(|s| s.problem.is_empty()).map(|s| s.name.clone()).collect();
    for skill in all.iter_mut().filter(|s| s.problem.is_empty()) {
        match skill.bare().map(String::from) {
            Some(bare) if names.contains(&bare) => skill.problem = format!("Another skill is named {bare} too, and that one counts. This one goes by {}.", skill.name),
            None if names.iter().any(|n| n.split_once('/').is_some_and(|(_, bare)| bare == skill.name)) => skill.problem = "There is another skill with this name. This one counts.".into(),
            _ => {}
        }
    }
    all.sort_by(|a, b| (a.from, a.name.to_lowercase()).cmp(&(b.from, b.name.to_lowercase())));
    Ok(all)
}

/// Why OMP left a skill of the person's out.
fn missing(paper: &Paper, warning: Option<&str>, file: &Path) -> String {
    match warning {
        _ if paper.line.is_empty() => "No model sees it, because it does not say when to use it. Edit it to fill that in.".into(),
        _ if paper.says("enabled", "false") => "No model sees it, because it says itself that it is switched off. Take the line with \"enabled\" out of SKILL.md.".into(),
        _ if paper.name.contains(['/', '\\']) => "No model sees it, because there is a slash in its name. Take that out of SKILL.md.".into(),
        Some(why) => format!("OMP left it out: {}", why.replace(&*file.to_string_lossy(), "SKILL.md")),
        None => "OMP left it out. Its settings may switch it off, the lines at the top of SKILL.md may be wrong, or another skill says the same.".into(),
    }
}

/// A skill without a name goes by that of its folder.
fn called(file: &Path, paper: Paper) -> String {
    Some(paper.name).filter(|n| !n.is_empty()).unwrap_or_else(|| file.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into())
}

/// The skills that a project brings along.
fn here(project: &Path, known: &[Skill]) -> Vec<Skill> {
    let known: HashSet<_> = known.iter().map(|s| &s.file).collect();
    let all = HERE.iter().flat_map(|at| files::shelf(&project.join(at.replace('/', "\\"))));
    all.filter(|(file, _)| !known.contains(file)).map(|(file, paper)| {
        let line = paper.line.clone();
        Skill { usual: When::Off, least: When::Off, ..Skill::new(&called(&file, paper), &line, file, From::Here) }
    }).collect()
}

/// How many extensions the person's OMP has.
fn unused(agent: &Path, plugins: &Path) -> usize {
    let packages = std::fs::read(plugins.join("package.json")).ok().and_then(|text| hub::json(&text).ok()).and_then(|p| p["dependencies"].as_object().map(|d| d.len())).unwrap_or(0);
    packages + std::fs::read_dir(agent.join("extensions")).into_iter().flatten().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count()
}

/// The person's own skills lie here, one folder each.
pub fn own() -> PathBuf {
    hub::agent().join("skills")
}

/// Asks OMP, which takes about half a second.
pub fn read(project: Option<&Path>) -> Result<Shelf, String> {
    let omp = hub::omp().ok_or("OMP is not installed. START.txt in the Luma folder has the line that gets it, or see omp.sh. Then try again.")?;
    // In a folder without anything, so that what a project brings along does not count.
    let nowhere = hub::home().join("empty");
    std::fs::create_dir_all(&nowhere).map_err(|e| format!("{} cannot be made: {e}", nowhere.display()))?;
    let lists = Lists::read(&omp)?;
    let mut command = Command::new(omp);
    command.args(["skill", "list", "--json"]).current_dir(&nowhere).creation_flags(CREATE_NO_WINDOW);
    let said = hub::finish(command, Duration::from_secs(20)).map_err(|e| format!("OMP did not say which skills there are: {e}"))?;
    if !said.status.success() {
        return Err(format!("OMP did not say which skills there are. {}", String::from_utf8_lossy(&said.stderr).trim()));
    }
    let mut all = sorted(&said.stdout, &lists, &own())?;
    all.extend(project.map(|p| here(p, &all)).unwrap_or_default());
    Ok(Shelf { all, unused: unused(&hub::agent(), &hub::agent().join("../plugins")) })
}

#[cfg(test)]
mod tests {
    use super::{From, Lists, Shelf, Skill, When, Wishes, here, overlay, sorted, unused};
    use serde_json::json;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn place(name: &str) -> PathBuf {
        let at = std::env::temp_dir().join(format!("luma-skills-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        at
    }

    fn put(shelf: &Path, name: &str, top: &str) -> PathBuf {
        let file = shelf.join(name).join("SKILL.md");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, format!("---\n{top}\n---\n\nBody\n")).unwrap();
        file
    }

    fn told(name: &str, source: &str, hide: bool, file: &Path) -> serde_json::Value {
        json!({ "name": name, "description": format!("for {name}"), "filePath": file, "baseDir": file.parent(), "source": source, "hide": hide, "later": 1 })
    }

    fn named<'a>(all: &'a [Skill], name: &str) -> &'a Skill {
        all.iter().find(|s| s.name == name).unwrap()
    }

    #[test]
    fn a_list_of_omp_is_read() {
        let own = place("list");
        let (a, b, c) = (put(&own, "a", "name: a\ndescription: for a"), put(&own, "b", "name: b"), put(&own, "c", "name: c\ndescription: for c"));
        put(&own, "d", "name: d\ndescription: for d\nenabled: false");
        let away = Path::new("gone");
        let list = json!({ "skills": [told("z", "agents:user", true, away), told("a", "native:user", false, &a), told("agents/a", "agents:user", false, away), told("x", "omp-plugins:user", false, away), told("y", "codex:project", false, away), told("", "native:user", false, away), told("mine", "skillshare:user", true, away)], "warnings": [{ "skillPath": "", "message": "hm" }] });
        let lists = Lists { ignored: vec!["c".into()], manual: vec!["mine".into()] };
        let all = sorted(list.to_string().as_bytes(), &lists, &own).unwrap();
        assert_eq!(all.iter().map(|s| (s.name.as_str(), s.from)).collect::<Vec<_>>(), [("a", From::Own), ("b", From::Own), ("c", From::Own), ("d", From::Own), ("agents/a", From::Shared), ("z", From::Shared), ("mine", From::Package)]);
        // One without a line on when to use it is not in OMP's list, and OMP does not say so.
        let without = named(&all, "b");
        assert!(without.problem.contains("when to use it") && without.least == When::Off && without.file == b);
        assert!(named(&all, "d").problem.contains("switched off"));
        // The person switched that one off in OMP itself, so here it can be switched on.
        let off = named(&all, "c");
        assert_eq!((off.usual, off.least, off.problem.as_str(), &off.file), (When::Off, When::Fits, "", &c));
        assert_eq!((named(&all, "z").usual, named(&all, "z").least), (When::Asked, When::Asked));
        assert_eq!((named(&all, "mine").usual, named(&all, "mine").least), (When::Asked, When::Fits));
        assert!(named(&all, "a").problem.contains("This one counts") && named(&all, "agents/a").problem.contains("that one counts"));
        assert_eq!(named(&all, "a").size, (3 + 1, 11));
        let _ = fs::remove_dir_all(&own);
    }

    #[test]
    fn a_text_too_long_to_show_still_has_its_size() {
        let at = place("size");
        let file = put(&at, "big", "name: big");
        fs::write(&file, "x".repeat(2 << 20)).unwrap();
        assert_eq!(Skill::new("big", "", file, From::Own).size.1, 1 << 19);
        let _ = fs::remove_dir_all(&at);
    }

    #[test]
    fn a_broken_list_is_no_list() {
        let none = place("none");
        for said in ["", "No skills", "[]", "{\"skills\": 3}", "{\"skills\": [{\"name\": 1}]}", "{\"skills\": ["] {
            assert!(sorted(said.as_bytes(), &Lists::default(), &none).is_err(), "{said}");
        }
        for said in ["{}", "\u{FEFF}{\"skills\": [{}]}"] {
            assert_eq!(sorted(said.as_bytes(), &Lists::default(), &none), Ok(vec![]));
        }
        assert_eq!(Shelf::default().all, vec![]);
    }

    #[test]
    fn the_choices_go_on_top_of_the_persons_own() {
        let lists = Lists { ignored: vec!["learned".into(), "old-*".into(), "back".into()], manual: vec!["slow".into(), "fast".into()] };
        let wishes: Wishes = [("off", When::Off), ("[odd", When::Off), ("say", When::Asked), ("back", When::Asked), ("fast", When::Fits), ("agents/x", When::Off), ("fine", When::Fits), ("slow", When::Off)].map(|(n, w)| (n.to_string(), w)).into();
        let set = &overlay(&wishes, &lists)["skills"];
        assert_eq!(set["ignoredSkills"], json!(["learned", "old-*", "\\[odd", "agents/x", "off", "slow"]));
        assert_eq!(set["manualSkills"], json!(["slow", "back", "say"]));
        assert_eq!([&set["enableClaudeProject"], &set["enableAgentsProject"], &set["enableSkillCommands"]], [&json!(false); 3]);
        assert_eq!(overlay(&Wishes::new(), &lists)["skills"]["ignoredSkills"], json!(lists.ignored));
    }

    #[test]
    fn what_a_folder_brings_is_only_shown() {
        let project = place("here");
        put(&project.join(".claude/skills"), "one", "name: one\ndescription: x");
        put(&project.join(".codex/skills"), "two", "description: y");
        let shared = put(&project.join(".agents\\skills"), "three", "name: three");
        let known = vec![Skill::new("three", "", shared, From::Shared)];
        let all = here(&project, &known);
        assert_eq!(all.iter().map(|s| (s.name.as_str(), s.from, s.least)).collect::<Vec<_>>(), [("one", From::Here, When::Off), ("two", From::Here, When::Off)]);
        let _ = fs::remove_dir_all(&project);
    }

    #[test]
    fn extensions_are_counted() {
        let at = place("unused");
        assert_eq!(unused(&at, &at.join("plugins")), 0);
        fs::create_dir_all(at.join("extensions/one")).unwrap();
        fs::create_dir_all(at.join("plugins")).unwrap();
        fs::write(at.join("plugins/package.json"), r#"{ "dependencies": { "a": "1", "b": "2" } }"#).unwrap();
        assert_eq!(unused(&at, &at.join("plugins")), 3);
        let _ = fs::remove_dir_all(&at);
    }
}
