//! The copies that chats get. The maker's own folder never reaches a chat. Luma writes another one, with a list of what goes
//! in: so nothing that would start by itself comes along, also not a kind of file that OMP knows and Luma does not. All of
//! the maker's lies under `files`, and what OMP takes by itself lies above it and is Luma's own.

use super::{Entry, File, Kind, Load, Look, Pack, Part, Stuff, Trouble, What, names, plain};
use crate::phone::gate::{hash, hex};
use crate::skills::{Paper, When, slug};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::io::{self, Write as _};
use std::path::Path;
use std::time::Duration;
use std::{fs, thread};

/// With all that stands before it, a path has at most so many letters. Many programs on Windows read none that is longer.
const DEEP: usize = 240;
/// By these names a maker leaves the folder of the whole thing open.
const ROOTS: [&str; 3] = ["CLAUDE_PLUGIN_ROOT", "PLUGIN_ROOT", "OMP_PLUGIN_ROOT"];
/// And by this one that of a skill.
const SKILL_DIR: &str = "CLAUDE_SKILL_DIR";
const MAIN: &str = "SKILL.md";
/// What a copy says of itself.
pub const CARD: &str = "luma.json";
/// What OMP reads first in it.
const LIST: &str = ".claude-plugin/plugin.json";

/// What a copy will hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// By their paths in the copy, with `/`.
    pub files: BTreeMap<String, Vec<u8>>,
    /// The name of its folder. The same choices give the same one.
    pub hash: String,
    /// The files that OMP reads by itself.
    pub read: Vec<String>,
    /// What `/name` can start, by the keys of its parts.
    pub texts: BTreeMap<String, Text>,
}

/// A skill or a command, as `/name` hands it on.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub command: bool,
    /// Its maker lets only a person start it.
    pub quiet: bool,
    /// The maker's name for it.
    pub name: String,
    pub line: String,
    pub size: (u64, u64),
    /// Where it lies in the copy.
    pub file: String,
    /// The folder its paths are meant from.
    pub from: String,
    /// Without its head, and with the folders filled in.
    pub body: String,
    /// What a model has to be told of the files it names.
    pub notes: Vec<String>,
    /// The helpers it names, each with the name that chats know it by.
    pub helpers: Vec<(String, String)>,
}

/// The two texts that come from above the folder of a thing, for its license. No copy gets them.
pub fn beside(path: &str) -> bool {
    path == "../LICENSE" || path == "../NOTICE"
}

/// The name that chats know the whole thing by.
pub fn plugin(pack: &Pack) -> String {
    if pack.plugin.is_empty() { slug(&pack.name) } else { pack.plugin.clone() }
}

/// One sum over all of these, whatever their order.
fn sum<'a>(files: impl Iterator<Item = (&'a str, &'a [u8])>) -> Result<String, String> {
    let mut all: Vec<_> = files.collect();
    all.sort();
    let mut text = vec![];
    for (path, bytes) in all {
        text.extend(path.bytes().chain([0]).chain(bytes.len().to_string().bytes()).chain([0]));
        text.extend_from_slice(bytes);
    }
    hash(&text).map(|sum| hex(&sum)).ok_or_else(|| "Windows could not work out a sum over the files.".into())
}

fn each(files: &BTreeMap<String, Vec<u8>>) -> impl Iterator<Item = (&str, &[u8])> {
    files.iter().map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
}

/// The sum that a yes to its programs holds for.
pub fn whole(load: &Load) -> Result<String, String> {
    sum(load.files.iter().map(|f| (f.path.as_str(), &*f.bytes)))
}

/// Whether the person allowed the programs of exactly these files.
pub fn allowed(pack: &Pack, load: &Load) -> bool {
    !pack.yes.is_empty() && whole(load).is_ok_and(|sum| sum == pack.yes)
}

/// Whether a path stays in the folder it is meant for. `names::refuse` looks much closer, but this has to hold in any case.
fn stays(path: &str) -> bool {
    path.split('/').all(|part| !["", ".", ".."].contains(&part) && !part.contains([':', '\\', '\0']))
}

/// Whether Windows can have these files, and all of them stay in their folder.
pub fn fits(load: &Load) -> Result<(), Trouble> {
    let own = || load.files.iter().filter(|f| !beside(&f.path));
    if let Some(file) = own().find(|f| !stays(&f.path)) {
        return Err(Trouble::Name(file.path.clone()));
    }
    names::refuse(&own().map(|f| Entry { path: f.path.clone(), mode: "100644".into(), size: f.bytes.len() as u64, ..Default::default() }).collect::<Vec<_>>())
}

/// Puts something in the place of what begins with a `$`. `with` gets the text from there on, and says how many bytes of it
/// go and what comes instead. It must not look far: a text can be all `$`. Nothing comes back if more than `most` bytes
/// would.
pub fn swap<'a>(text: &str, most: usize, with: impl Fn(&str) -> Option<(usize, &'a str)>) -> Option<String> {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find('$') {
        let from = &rest[at..];
        let (long, new) = with(from).unwrap_or((1, "$"));
        out.push_str(&rest[..at]);
        out.push_str(new);
        rest = &from[long..];
        if out.len() > most {
            return None;
        }
    }
    out.push_str(rest);
    (out.len() <= most).then_some(out)
}

/// Fills in the folders that a maker left open, with or without braces. That of the project stays as it is.
fn fill(text: &str, root: &str, skill: Option<&str>) -> String {
    let with = |from: &str| {
        let open = from[1..].starts_with('{');
        let start = &from[1 + usize::from(open)..];
        let (name, rest) = start.split_at(start.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(start.len()));
        let new = if name == SKILL_DIR { skill } else { ROOTS.contains(&name).then_some(root) };
        Some((if open { rest.starts_with('}').then_some(name.len() + 3)? } else { name.len() + 1 }, new?))
    };
    swap(text, usize::MAX, with).unwrap_or_default()
}

/// One line of words that somebody else wrote: without breaks, and without letters that nobody sees.
pub fn line(text: &str, most: usize) -> String {
    let hidden: HashSet<usize> = plain::unseen(text).map(|(at, _)| at).collect();
    let seen: String = text.char_indices().filter(|(at, _)| !hidden.contains(at)).map(|(_, c)| c).collect();
    let words = seen.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(most).collect()
}

/// A text under a head of Luma's. Both lines stand in quotes, or OMP would read a name with a `:` as something else.
fn headed(name: &str, line: &str, more: &str, body: &str) -> String {
    // OMP puts the line of each skill between marks of its own.
    let quoted = |text: &str| Value::from(text.replace(['<', '>'], " ")).to_string();
    format!("---\nname: {}\ndescription: {}\n{more}---\n\n{}\n", quoted(name), quoted(line), body.trim_matches('\n'))
}

/// The tools of a helper by the names OMP has for them. What starts more helpers is left out, and so is a tool with a
/// condition, such as `Bash(git *)`, because OMP would take it for all of `bash`.
fn tools(theirs: &[String]) -> Vec<&str> {
    let mut all: Vec<&str> = vec![];
    for tool in theirs {
        let name = match tool.to_lowercase().as_str() {
            "task" | "agent" => continue,
            "ls" | "notebookread" | "webfetch" | "skill" => "read",
            "multiedit" | "notebookedit" => "edit",
            "websearch" => "web_search",
            "todowrite" | "todoread" => "todo",
            "askuserquestion" => "ask",
            other if !other.is_empty() && other.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') => tool,
            _ => continue,
        };
        if !all.iter().any(|one| one.eq_ignore_ascii_case(name)) {
            all.push(name);
        }
    }
    all
}

/// So many files that are not there are named in a text.
const LACKS: usize = 20;

/// Whether a word stands in a text, and not only inside a longer one.
fn says(text: &str, word: &str) -> bool {
    let inside = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    !word.is_empty() && text.match_indices(word).any(|(at, _)| !text[..at].ends_with(|c| inside(c) || c == '.') && !text[at + word.len()..].starts_with(inside))
}

/// The folder of a file, and its name.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.into() } else if name.is_empty() { folder.into() } else { format!("{folder}/{name}") }
}

/// A path as it stands in a folder, or the whole of it if it lies elsewhere.
fn seen_from<'a>(folder: &str, path: &'a str) -> &'a str {
    if folder.is_empty() { path } else { path.strip_prefix(folder).and_then(|rest| rest.strip_prefix('/')).unwrap_or(path) }
}

/// What the helpers of a thing are called in chats, by their keys.
fn helpers(look: &Look, plugin: &str) -> BTreeMap<String, String> {
    let mut parts: Vec<_> = look.parts.iter().filter(|p| matches!(p.kind, Kind::Agent { .. })).collect();
    parts.sort_by_key(|p| &p.key);
    let mut all = BTreeMap::new();
    for part in parts {
        let own = Some(slug(&part.name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "helper".into());
        let name = (1..).map(|n| if n == 1 { format!("{plugin}:{own}") } else { format!("{plugin}:{own}-{n}") }).find(|name| !all.values().any(|v| v == name));
        all.extend(name.map(|name| (part.key.clone(), name)));
    }
    all
}

/// What a file is called with the folder it lies in, as texts name it.
fn last_two(path: &str) -> &str {
    path.rmatch_indices('/').nth(1).map_or(path, |(at, _)| &path[at + 1..])
}

/// What is worked out first for a copy.
struct Work<'a> {
    pack: &'a Pack,
    plugin: String,
    /// The maker's folder in the copy.
    top: String,
    helpers: BTreeMap<String, String>,
    /// The parts that are a text, taken apart.
    texts: Vec<(&'a Part, Paper)>,
    /// The folders that have a skill in them.
    folders: Vec<&'a str>,
    packed: Vec<&'a File>,
    /// Where the others lie in the maker's folder of the copy, by their own paths.
    at: BTreeMap<&'a str, String>,
    /// The path to all copies has a blank in it, as the name of a person has.
    blank: bool,
}

impl<'a> Work<'a> {
    fn new(pack: &'a Pack, load: &'a Load, look: &'a Look, also: &[String], made: &Path) -> Result<Self, String> {
        fits(load).map_err(|why| why.words())?;
        let texts: Vec<_> = look.parts.iter().filter(|p| !matches!(p.kind, Kind::Server(_) | Kind::Unused(_)) && !beside(&p.file)).filter_map(|p| Some((p, Paper::read(load.file(&p.file)?.text()?)))).collect();
        let open = allowed(pack, load);
        let goes = |f: &&File| open || texts.iter().any(|(p, _)| p.file == f.path) || names::stuff(&f.path, &f.bytes) != Stuff::Other;
        let (inside, packed) = load.files.iter().filter(|f| !beside(&f.path)).partition(goes);
        let plugin = plugin(pack);
        let mut work = Self {
            top: match pack.what {
                What::Plugin => "files".into(),
                What::Skill => format!("files/{}", pack.names.get("skill:").unwrap_or(&pack.id)),
            },
            helpers: helpers(look, &plugin),
            folders: texts.iter().filter(|(p, _)| p.kind == Kind::Skill).map(|(p, _)| split(&p.file).0).collect(),
            at: BTreeMap::new(),
            blank: made.to_string_lossy().contains(' '),
            pack,
            plugin,
            texts,
            packed,
        };
        work.at = work.places(inside, also)?;
        Ok(work)
    }

    /// Whether models may pick a part by themselves.
    fn live(&self, part: &Part, also: &[String]) -> bool {
        part.kind == Kind::Skill && (also.contains(&part.key) || (!part.quiet && self.pack.when.get(&part.key) == Some(&When::Fits)))
    }

    /// Where each file goes. OMP takes any `SKILL.md` that it finds, so only those that models may pick keep that name.
    fn places(&self, inside: Vec<&'a File>, also: &[String]) -> Result<BTreeMap<&'a str, String>, String> {
        // A folder can have the name that a file gets here, so the folders count as well.
        let mut taken: HashSet<String> = inside.iter().flat_map(|f| f.path.match_indices('/').map(|(at, _)| f.path[..at].to_lowercase())).collect();
        let (mains, others): (Vec<_>, Vec<_>) = inside.into_iter().partition(|f| names::is(&f.path, MAIN));
        let mut at = BTreeMap::new();
        for file in others.into_iter().chain(mains) {
            let (folder, name) = split(&file.path);
            let place = match names::is(name, MAIN) {
                false => file.path.clone(),
                true if self.texts.iter().any(|(p, _)| p.file == file.path && self.live(p, also)) => join(folder, MAIN),
                true => (1..).map(|n| join(folder, &if n == 1 { "SKILL.txt".to_string() } else { format!("SKILL-{n}.txt") })).find(|path| !taken.contains(&path.to_lowercase())).unwrap_or_default(),
            };
            if !taken.insert(place.to_lowercase()) {
                return Err(Trouble::Name(file.path.clone()).words());
            }
            at.insert(file.path.as_str(), place);
        }
        Ok(at)
    }

    /// The folder of the skill that a file belongs to: the one that lies closest over it.
    fn skill(&self, path: &str) -> Option<&'a str> {
        let over = |dir: &&&str| dir.is_empty() || path.strip_prefix(**dir).is_some_and(|rest| rest.starts_with('/'));
        self.folders.iter().filter(over).max_by_key(|dir| dir.len()).copied()
    }

    /// What a model has to be told of the files that a text names: some are not there, and some have another name.
    fn notes(&self, text: &str, folder: &str) -> Vec<String> {
        // "run" alone is no file yet.
        let word = |path: &'a str| Some(split(path).1).filter(|name| name.contains('.')).unwrap_or(last_two(path));
        // The sentences are Luma's, and a name of a maker's could go on with them. No name on Windows has such a mark in it.
        let named = |path: &str| format!("\"{path}\"");
        let mut lacks: Vec<_> = self.packed.iter().filter(|f| says(text, word(&f.path)) || names::folder_said(text, &f.path)).map(|f| named(seen_from(folder, &f.path))).collect();
        let more = lacks.len().saturating_sub(LACKS);
        lacks.truncate(LACKS);
        lacks.extend((more > 0).then(|| format!("and {more} more")));
        let other: Vec<_> = self.at.iter().filter(|(path, at)| *path != at && path.contains('/') && says(text, last_two(path))).map(|(path, at)| format!("{} is {}", named(last_two(path)), named(last_two(at)))).collect();
        let mut notes = vec![];
        if self.blank && fill(text, "", Some("")) != text {
            notes.push("There is a blank in the path of its folder, so a command needs that path in quotes.".into());
        }
        if !lacks.is_empty() {
            notes.push(format!("These files are not here, because the person has not allowed them: {}. Say so if you need them.", lacks.join(", ")));
        }
        if !other.is_empty() {
            notes.push(format!("These files have another name here: {}.", other.join(", ")));
        }
        notes
    }

    fn noted(&self, text: &str, folder: &str) -> String {
        let notes = self.notes(text, folder);
        if notes.is_empty() { text.into() } else { format!("{}\n\n{}\n", text.trim_end_matches('\n'), notes.join("\n")) }
    }

    /// What stands in a file of the copy, before the folders are filled in.
    fn holds(&self, file: &File) -> Vec<u8> {
        let folder = split(&file.path).0;
        if let Some((part, paper)) = self.texts.iter().find(|(p, _)| p.file == file.path) {
            let name = self.helpers.get(&part.key).or_else(|| self.pack.names.get(&part.key)).unwrap_or(&part.name);
            let about = Some(line(&part.line, 1024)).filter(|l| !l.is_empty()).unwrap_or_else(|| line(&self.pack.title, 1024));
            return headed(name, &about, "", &self.noted(&paper.body, folder)).into_bytes();
        }
        let told = names::stuff(&file.path, &file.bytes) == Stuff::Text && [".md", ".txt"].iter().any(|end| file.path.to_lowercase().ends_with(end));
        match file.text().filter(|_| told) {
            Some(text) => self.noted(text, self.skill(&file.path).unwrap_or_default()).into_bytes(),
            None => file.bytes.to_vec(),
        }
    }

    /// The helpers as OMP reads them. Nothing else of their heads goes along: a helper could name a model there, and who pays
    /// for it is not its maker's to say.
    fn agents(&self) -> Vec<(String, Vec<u8>)> {
        let one = |(n, (key, name)): (usize, (&String, &String))| {
            let (part, paper) = self.texts.iter().find(|(p, _)| p.key == *key)?;
            let Kind::Agent { tools: theirs } = &part.kind else { return None };
            // Without these two lines it would get all tools, and all servers of the chat. OMP does not count what a server
            // gives as a tool. So one of whose tools none is left has an empty list.
            let more = if theirs.is_empty() { String::new() } else { format!("tools: {}\nmcp: none\n", json!(tools(theirs))) };
            let about = line(&format!("From the plugin {}. {}", self.plugin, part.line), 300);
            Some((format!("agents/{}.md", n + 1), headed(name, &about, &more, &self.noted(&paper.body, "")).into_bytes()))
        };
        self.helpers.iter().enumerate().filter_map(one).collect()
    }

    /// What `/name` starts, by the keys of the parts. `here` is the folder of the copy.
    fn started(&self, here: &str) -> BTreeMap<String, Text> {
        let one = |(p, paper): &(&Part, Paper)| {
            let skill = match p.kind {
                Kind::Skill => Some(split(&p.file).0),
                Kind::Command => None,
                _ => return None,
            };
            let from = format!("{here}/{}", join(&self.top, skill.unwrap_or_default()));
            let called = |key: &String| Some((self.texts.iter().find(|(p, _)| p.key == *key)?.0.name.clone(), self.helpers.get(key)?.clone()));
            let text = Text {
                command: skill.is_none(),
                quiet: p.quiet,
                name: p.name.clone(),
                line: p.line.clone(),
                size: p.size,
                file: join(&self.top, self.at.get(p.file.as_str())?),
                body: fill(&paper.body, &format!("{here}/{}", self.top), skill.is_some().then_some(from.as_str())),
                notes: self.notes(&paper.body, skill.unwrap_or_default()),
                helpers: p.needs.iter().filter_map(called).collect(),
                from,
            };
            Some((p.key.clone(), text))
        };
        self.texts.iter().filter_map(one).collect()
    }
}

/// Works out the copy of a thing as the person has it now. What is in `also` counts as `When::Fits`. The same in gives the
/// same out.
pub fn plan(pack: &Pack, load: &Load, look: &Look, also: &[String], made: &Path) -> Result<Plan, String> {
    let work = Work::new(pack, load, look, also, made)?;
    let mut files: BTreeMap<String, Vec<u8>> = work.at.iter().filter_map(|(path, at)| Some((join(&work.top, at), work.holds(load.file(path)?)))).collect();
    let listed: Vec<String> = work.texts.iter().filter(|(p, _)| work.live(p, also)).filter_map(|(p, _)| Some(join(&work.top, work.at.get(p.file.as_str())?))).collect();
    let skills: Vec<_> = listed.iter().map(|file| format!("./{}", split(file).0)).collect();
    files.insert(LIST.into(), json!({ "name": work.plugin, "skills": skills }).to_string().into_bytes());
    let agents = if pack.helpers { work.agents() } else { vec![] };
    let agent_files: Vec<String> = agents.iter().map(|(file, _)| file.clone()).collect();
    files.extend(agents);

    // What is filled in is this very folder, so its name comes from the texts as they are before that.
    let card = json!({ "pack": pack.id, "commit": pack.commit }).to_string();
    let hash = sum(each(&files).chain([(CARD, card.as_bytes())]))?[..16].to_string();
    let here = made.join(&hash).to_string_lossy().replace('\\', "/");
    let root = format!("{here}/{}", work.top);
    let is_text = |path: &str| work.texts.iter().any(|(p, _)| p.file == path) || load.file(path).is_some_and(|f| names::stuff(path, &f.bytes) == Stuff::Text);
    let theirs = work.at.iter().filter(|(path, _)| is_text(path)).map(|(path, at)| (join(&work.top, at), work.skill(path)));
    for (file, skill) in theirs.chain(agent_files.iter().map(|file| (file.clone(), None))) {
        if let Some(bytes) = files.get_mut(&file) && let Ok(text) = std::str::from_utf8(bytes) {
            *bytes = fill(text, &root, skill.map(|dir| join(&root, dir)).as_deref()).into_bytes();
        }
    }

    let programs = work.packed.is_empty() && load.files.iter().any(|f| !beside(&f.path) && names::stuff(&f.path, &f.bytes) == Stuff::Other);
    let card = json!({ "pack": pack.id, "commit": pack.commit, "files": files.len(), "sum": sum(each(&files))?, "programs": programs });
    files.insert(CARD.into(), card.to_string().into_bytes());
    if let Some(path) = files.keys().find(|path| !stays(path)) {
        return Err(Trouble::Name(path.clone()).words());
    }
    let long = |text: &str| text.encode_utf16().count();
    if files.keys().any(|path| long(&here) + ".part/".len() + long(path) > DEEP) {
        return Err("Its folders are too deep for Windows.".into());
    }
    let read = [CARD, LIST].map(String::from).into_iter().chain(listed).chain(agent_files).collect();
    Ok(Plan { files, hash, read, texts: work.started(&here) })
}

/// Each change of the disk goes through here. Another program, such as a virus scanner, may hold a new file for a while,
/// so what fails for that reason is tried again for eight seconds. Never on the window's thread.
pub fn patient<T>(mut change: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    #[cfg(test)]
    tests::may_go_on()?;
    for wait in [100, 200, 400, 800, 1500, 2000, 3000] {
        match change() {
            // Not allowed, in use, locked.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    change()
}

const UNMADE: &str = "They could not be put in place. Nothing was changed.";

/// In words for the person.
pub fn unmade(why: impl std::fmt::Display) -> String {
    format!("{UNMADE} {why}")
}

/// What is behind them, for a sentence that says itself what became of it.
pub fn reason(words: &str) -> &str {
    words.strip_prefix(UNMADE).unwrap_or(words).trim_start()
}

/// Whether a folder holds exactly what is planned, byte by byte, and nothing else.
pub fn same(plan: &Plan, folder: &Path) -> bool {
    fn look(plan: &Plan, folder: &Path, at: &str, found: &mut usize) -> io::Result<bool> {
        for entry in fs::read_dir(folder.join(at))? {
            let entry = entry?;
            let (kind, path) = (entry.file_type()?, join(at, &entry.file_name().to_string_lossy()));
            // A link is neither. A folder that nothing planned lies in was put there by somebody else.
            let fine = if kind.is_dir() {
                let inside = format!("{path}/");
                plan.files.keys().any(|file| file.starts_with(&inside)) && look(plan, folder, &path, found)?
            } else {
                *found += 1;
                kind.is_file() && plan.files.get(&path).is_some_and(|bytes| entry.metadata().is_ok_and(|m| m.len() == bytes.len() as u64) && fs::read(entry.path()).is_ok_and(|now| now == *bytes))
            };
            if !fine {
                return Ok(false);
            }
        }
        Ok(true)
    }
    let mut found = 0;
    look(plan, folder, "", &mut found).unwrap_or(false) && found == plan.files.len()
}

/// Puts a copy down, unless it lies there already. Gives the name of its folder.
pub fn write(plan: &Plan, made: &Path) -> Result<String, String> {
    let (to, part) = (made.join(&plan.hash), made.join(format!("{}.part", plan.hash)));
    if same(plan, &to) {
        return Ok(plan.hash.clone());
    }
    let gone = |folder: &Path| patient(|| if folder.exists() { fs::remove_dir_all(folder) } else { Ok(()) });
    let put = || {
        gone(&part)?;
        for (path, bytes) in &plan.files {
            let file = part.join(path);
            patient(|| {
                fs::create_dir_all(file.parent().unwrap_or(&part))?;
                fs::File::create_new(&file)?.write_all(bytes)
            })?;
        }
        // Windows puts no folder in the place of a full one.
        gone(&to)?;
        patient(|| fs::rename(&part, &to))
    };
    put().map_err(|why| {
        let _ = gone(&part);
        unmade(why)
    })?;
    Ok(plan.hash.clone())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::market::sample;
    use std::cell::Cell;
    use std::path::PathBuf;

    thread_local! {
        /// How many changes of the disk may still be made. Then it is as if Luma had been ended.
        static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
    }

    pub fn stop_after(steps: Option<usize>) {
        LEFT.set(steps);
    }

    pub fn may_go_on() -> io::Result<()> {
        match LEFT.get() {
            Some(0) => Err(io::Error::other("Luma was ended.")),
            left => {
                LEFT.set(left.map(|n| n - 1));
                Ok(())
            }
        }
    }

    /// An empty folder with a blank and a letter in its path that is not ASCII.
    pub fn home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("luma packs ü {} {name}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("market").join("made")).unwrap();
        fs::create_dir_all(home.join("market").join("kept")).unwrap();
        home
    }

    fn of(name: &str, change: impl FnOnce(&mut Pack, &mut Load)) -> (Pack, Load, Look) {
        let mut load = sample::load(name);
        let look = sample::look(name);
        let mut pack = sample::pack("a1b2c3d4", &load, &look);
        change(&mut pack, &mut load);
        (pack, load, look)
    }

    fn made() -> &'static Path {
        Path::new("C:\\made")
    }

    fn planned((pack, load, look): &(Pack, Load, Look)) -> Plan {
        plan(pack, load, look, &[], made()).unwrap()
    }

    fn text<'a>(plan: &'a Plan, file: &str) -> &'a str {
        std::str::from_utf8(plan.files.get(file).unwrap_or_else(|| panic!("no {file} in {:?}", plan.files.keys()))).unwrap()
    }

    #[test]
    fn packed_files_are_told_if_the_text_names_only_their_folder() {
        let told = |body: &str, files: usize| {
            let mut load = sample::load("writing-kit");
            for file in load.files.iter_mut().filter(|f| f.path == "skills/draft/SKILL.md") {
                file.bytes = format!("---\nname: draft\ndescription: Drafts.\n---\n{body}").into_bytes().into();
            }
            load.files.extend((0..files).map(|n| File { path: format!("skills/draft/scripts/{n}.py"), bytes: b"print(1)".as_slice().into() }));
            let look = crate::market::read::look(&load);
            let pack = sample::pack("a1b2c3d4", &load, &look);
            let plan = plan(&pack, &load, &look, &[], Path::new("C:/made")).unwrap();
            text(&plan, "files/skills/draft/SKILL.txt").split_once("These files are not here").map(|(_, rest)| rest.to_string())
        };
        assert!(told("The helpers lie in `scripts/`. Run each with `--help` first.", 1).unwrap().contains("\"scripts/0.py\""));
        assert!(told("Look into the scripts folder.", 30).unwrap().contains(", and 11 more. Say so"));
        assert_eq!([told("Write a good one.", 1), told("Put your `scripts/new.py` there, and see manuscripts/.", 1)], [None, None]);
    }

    #[test]
    fn a_plugin_nobody_chose_anything_for() {
        let kit = of("writing-kit", |_, _| {});
        let plan = planned(&kit);
        let files: Vec<&str> = plan.files.keys().map(String::as_str).collect();
        // All of the maker's lies under `files`, and no skill can be found by itself. The two programs are packed.
        assert_eq!(files, [
            ".claude-plugin/plugin.json", "files/.claude-plugin/plugin.json", "files/.mcp.json", "files/README.md", "files/agents/reader.md", "files/commands/review.md", "files/hooks/hooks.json",
            "files/skills/draft/SKILL.txt", "files/skills/headlines/SKILL.txt", "luma.json",
        ]);
        assert_eq!(text(&plan, LIST), r#"{"name":"writing-kit","skills":[]}"#);
        assert_eq!(plan.read, [CARD, LIST]);
        let card: Value = serde_json::from_str(text(&plan, CARD)).unwrap();
        assert_eq!((&card["pack"], &card["programs"], &card["files"]), (&json!("a1b2c3d4"), &json!(false), &json!(9)));

        let draft = text(&plan, "files/skills/draft/SKILL.txt");
        assert!(draft.starts_with("---\nname: \"draft\"\ndescription: \"Drafts a post, "), "{draft}");
        let root = format!("C:/made/{}/files", plan.hash);
        assert!(draft.contains(&format!("Run `node {root}/scripts/check.mjs text.md`")), "{draft}");
        assert!(draft.ends_with("\n\nThese files are not here, because the person has not allowed them: \"scripts/check.mjs\". Say so if you need them.\n"), "{draft}");
        assert!(text(&plan, "files/commands/review.md").starts_with("---\nname: \"writing-kit:review\"\ndescription: \"Reads a text"));

        // What `/name` hands on.
        assert_eq!(plan.texts.keys().collect::<Vec<_>>(), ["command:commands/review.md", "skill:skills/draft", "skill:skills/headlines"]);
        let review = &plan.texts["command:commands/review.md"];
        assert_eq!((review.command, &review.from, &review.file), (true, &root, &"files/commands/review.md".into()));
        assert_eq!(review.helpers, [("reader".into(), "writing-kit:reader".into())]);
        let draft = &plan.texts["skill:skills/draft"];
        assert_eq!((draft.from.as_str(), draft.file.as_str()), (format!("{root}/skills/draft").as_str(), "files/skills/draft/SKILL.txt"));
        assert!(draft.body.starts_with("# Draft") && !draft.body.contains("not allowed") && draft.notes.len() == 1);
        // The same in, the same out, and any other choice gives another copy.
        assert_eq!(planned(&kit), plan);
        assert_ne!(planned(&of("writing-kit", |pack, _| pack.helpers = true)).hash, plan.hash);
    }

    #[test]
    fn only_what_fits_can_be_found() {
        let kit = of("writing-kit", |pack, _| pack.when.extend([("skill:skills/draft".into(), When::Fits)]));
        let plan = planned(&kit);
        assert_eq!(text(&plan, LIST), r#"{"name":"writing-kit","skills":["./files/skills/draft"]}"#);
        assert!(plan.files.contains_key("files/skills/draft/SKILL.md") && plan.files.contains_key("files/skills/headlines/SKILL.txt"));
        assert_eq!(plan.read, [CARD, LIST, "files/skills/draft/SKILL.md"]);
        // A swarm can be lent another one.
        let lent = super::plan(&kit.0, &kit.1, &kit.2, &["skill:skills/headlines".into()], made()).unwrap();
        assert_eq!(text(&lent, LIST), r#"{"name":"writing-kit","skills":["./files/skills/draft","./files/skills/headlines"]}"#);
        assert_ne!(lent.hash, plan.hash);

        // One that only a person may start is never found, whatever the record says, unless it is lent.
        let (pack, load, mut look) = kit;
        look.parts[0].quiet = true;
        let quiet = super::plan(&pack, &load, &look, &[], made()).unwrap();
        assert!(quiet.files.contains_key("files/skills/draft/SKILL.txt") && quiet.texts["skill:skills/draft"].quiet);
        assert!(super::plan(&pack, &load, &look, &["skill:skills/draft".into()], made()).unwrap().files.contains_key("files/skills/draft/SKILL.md"));
    }

    #[test]
    fn programs_only_with_a_yes_for_these_very_files() {
        let mut kit = of("writing-kit", |pack, load| pack.yes = whole(load).unwrap());
        let plan = planned(&kit);
        assert!(plan.files.contains_key("files/scripts/check.mjs") && plan.files.contains_key("files/hooks/start.mjs"));
        assert!(text(&plan, CARD).contains("\"programs\":true") && plan.texts["skill:skills/draft"].notes.is_empty());
        // Another letter in a text, and the yes holds no more.
        kit.1.files.iter_mut().find(|f| f.path == "README.md").unwrap().bytes = b"other".as_slice().into();
        assert!(!allowed(&kit.0, &kit.1) && !planned(&kit).files.contains_key("files/scripts/check.mjs"));
        kit.0.yes.clear();
        assert!(!allowed(&kit.0, &kit.1));
    }

    #[test]
    fn a_single_skill_lies_under_its_name() {
        let chart = of("flow-chart", |pack, load| {
            pack.names.insert("skill:".into(), "my-chart".into());
            pack.when.insert("skill:".into(), When::Fits);
            load.files.push(File { path: "../LICENSE".into(), bytes: b"MIT".as_slice().into() });
        });
        let plan = planned(&chart);
        assert_eq!(plan.files.keys().map(String::as_str).collect::<Vec<_>>(), [LIST, "files/my-chart/SKILL.md", "files/my-chart/more/SKILL.txt", CARD]);
        assert_eq!(text(&plan, LIST), r#"{"name":"flow-chart","skills":["./files/my-chart"]}"#);
        let main = text(&plan, "files/my-chart/SKILL.md");
        // Nothing else of the maker's head goes along, and the text says what is different here.
        assert!(main.starts_with("---\nname: \"my-chart\"\n") && !main.contains("allowed-tools"), "{main}");
        assert!(main.ends_with("not allowed them: \"scripts/add.py\". Say so if you need them.\nThese files have another name here: \"more/skill.md\" is \"more/SKILL.txt\".\n"), "{main}");
    }

    #[test]
    fn helpers_get_a_head_of_lumas() {
        let mut kit = of("writing-kit", |pack, _| pack.helpers = true);
        kit.2.parts.iter_mut().filter(|p| p.key.starts_with("agent:")).for_each(|p| p.line = "x\n---\nmodel: dear \u{200b}".repeat(40));
        let plan = planned(&kit);
        let helper = text(&plan, "agents/1.md");
        let lines: Vec<&str> = helper.lines().collect();
        assert_eq!((lines[0], lines[1], &lines[3..6]), ("---", "name: \"writing-kit:reader\"", ["tools: [\"Read\",\"Grep\"]", "mcp: none", "---"].as_slice()), "{helper}");
        let about: String = serde_json::from_str(lines[2].strip_prefix("description: ").unwrap()).unwrap();
        assert!(about.starts_with("From the plugin writing-kit. x --- model: dear x") && about.chars().count() == 300, "{about}");
        assert_eq!(plan.read, [CARD, LIST, "agents/1.md"]);
        // Two of one name.
        let mut second = kit.2.parts.iter().find(|p| p.key.starts_with("agent:")).unwrap().clone();
        second.key = "agent:agents/z.md".into();
        kit.2.parts.push(second);
        assert_eq!(helpers(&kit.2, "x").into_values().collect::<Vec<_>>(), ["x:reader", "x:reader-2"]);
    }

    #[test]
    fn a_helper_never_gets_more_tools_than_its_maker_names() {
        let tools = |all: &[&str]| tools(&all.iter().map(|t| t.to_string()).collect::<Vec<_>>()).into_iter().map(String::from).collect::<Vec<_>>();
        assert_eq!(tools(&["Read", "Grep", "WebSearch", "LS", "MultiEdit"]), ["Read", "Grep", "web_search", "edit"]);
        assert!(tools(&["Task", "Bash(git *)", "mcp__x__*", "*", ""]).is_empty());
        // None is left, so it gets none: without the line it would get all.
        let mut kit = of("writing-kit", |pack, _| pack.helpers = true);
        kit.2.parts.iter_mut().filter(|p| p.key.starts_with("agent:")).for_each(|p| p.kind = Kind::Agent { tools: vec!["Task".into()] });
        assert!(text(&planned(&kit), "agents/1.md").contains("\ntools: []\nmcp: none\n"));
        // Its maker names no tools at all: then it may have what the chat has.
        kit.2.parts.iter_mut().filter(|p| p.key.starts_with("agent:")).for_each(|p| p.kind = Kind::Agent { tools: vec![] });
        let all = planned(&kit);
        assert!(!text(&all, "agents/1.md").contains("\ntools:") && !text(&all, "agents/1.md").contains("\nmcp:"));
    }

    #[test]
    fn folders_are_filled_in() {
        let fill = |text: &str| fill(text, "C:/a/files", Some("C:/a/files/s"));
        assert_eq!(fill("${CLAUDE_PLUGIN_ROOT}/x $PLUGIN_ROOT/y ${OMP_PLUGIN_ROOT}"), "C:/a/files/x C:/a/files/y C:/a/files");
        assert_eq!(fill("${CLAUDE_SKILL_DIR}/x $CLAUDE_SKILL_DIR."), "C:/a/files/s/x C:/a/files/s.");
        let same = "${CLAUDE_PROJECT_DIR} $PLUGIN_ROOTS $5 $ ${ ${} $ü $$ ${ü} ${PLUGIN_ROOT:-x} ${CLAUDE_PLUGIN_ROOT";
        assert_eq!(fill(same), same);
        // Two texts that would take minutes if each `$` were looked at up to the end.
        for part in ["${", "${A"] {
            let (long, start) = (part.repeat(1024 * 1024 / part.len()), std::time::Instant::now());
            assert!(fill(&long) == long && start.elapsed().as_secs() < 2, "{:?}", start.elapsed());
        }
        assert_eq!(super::fill("$CLAUDE_SKILL_DIR", "r", None), "$CLAUDE_SKILL_DIR");
        assert!(says("run scripts/add.py.", "add.py") && !says("run madd.py", "add.py") && !says("add.pyc", "add.py") && !says("x", ""));
        assert_eq!(line("a\r\n  b\u{202e}c\n", 3), "a b");
    }

    #[test]
    fn no_file_leaves_its_folder() {
        for path in ["../x", "a/../../x", "C:\\x", "C:/x", "/x", "a//b", "a/./b", "", "a\\b", "x:y", "../LICENSE/x", "../license"] {
            let bad = of("minutes", |_, load| load.files.push(File { path: path.into(), bytes: b"x".as_slice().into() }));
            assert!(plan(&bad.0, &bad.1, &bad.2, &[], made()).is_err(), "{path}");
        }
        // The names in the record come out of a file too.
        let bad = of("minutes", |pack, _| drop(pack.names.insert("skill:".into(), "../../x".into())));
        assert!(plan(&bad.0, &bad.1, &bad.2, &[], made()).is_err());
        // Two that Windows takes for one.
        let bad = of("minutes", |_, load| load.files.extend(["b.md", "B.md"].map(|path| File { path: path.into(), bytes: b"x".as_slice().into() })));
        assert!(plan(&bad.0, &bad.1, &bad.2, &[], made()).is_err());
        let deep = of("minutes", |_, load| load.files.push(File { path: format!("{}x.md", "folder/".repeat(20)), bytes: b"x".as_slice().into() }));
        assert_eq!(plan(&deep.0, &deep.1, &deep.2, &[], &made().join("x".repeat(100))).unwrap_err(), "Its folders are too deep for Windows.");
        // The maker has a SKILL.txt as well.
        let two = planned(&of("minutes", |_, load| load.files.push(File { path: "SKILL.txt".into(), bytes: b"x".as_slice().into() })));
        assert!(two.files.contains_key("files/minutes/SKILL.txt") && two.files.contains_key("files/minutes/SKILL-2.txt"));
        // Or a folder that is called so.
        let two = planned(&of("minutes", |_, load| load.files.push(File { path: "Skill.txt/a.md".into(), bytes: b"x".as_slice().into() })));
        assert!(two.files.contains_key("files/minutes/Skill.txt/a.md") && two.files.contains_key("files/minutes/SKILL-2.txt"));
        let bad = of("minutes", |_, load| load.files.extend(["B.md", "b.md/a.md"].map(|path| File { path: path.into(), bytes: b"x".as_slice().into() })));
        assert!(plan(&bad.0, &bad.1, &bad.2, &[], made()).is_err());
    }

    #[test]
    fn a_blank_in_the_path_is_said() {
        let kit = of("writing-kit", |_, _| {});
        let notes = |made: &str| super::plan(&kit.0, &kit.1, &kit.2, &[], Path::new(made)).unwrap().texts.into_values().map(|text| text.notes.concat()).collect::<Vec<_>>();
        // Only the draft names the folder it lies in.
        assert_eq!(notes("C:\\a b").iter().map(|n| n.starts_with("There is a blank in the path")).collect::<Vec<_>>(), [false, true, false]);
        assert!(notes("C:\\ab").iter().all(|n| !n.contains("blank")));
    }

    #[test]
    fn a_changed_copy_is_written_anew() {
        let made = home("write").join("market").join("made");
        let kit = of("writing-kit", |pack, _| pack.when.extend([("skill:skills/draft".into(), When::Fits)]));
        let plan = plan(&kit.0, &kit.1, &kit.2, &[], &made).unwrap();
        let folder = made.join(write(&plan, &made).unwrap());
        assert!(same(&plan, &folder) && fs::read_dir(&made).unwrap().count() == 1);
        let changes: [&dyn Fn(); 5] = [
            &|| fs::write(folder.join("files/README.md"), "other").unwrap(),
            &|| fs::write(folder.join(".mcp.json"), "{}").unwrap(),
            &|| fs::remove_file(folder.join("luma.json")).unwrap(),
            &|| fs::create_dir_all(folder.join("rules")).unwrap(),
            &|| fs::write(folder.join("files/skills/headlines/SKILL.md"), "x").unwrap(),
        ];
        for change in changes {
            change();
            assert!(!same(&plan, &folder));
            write(&plan, &made).unwrap();
            assert!(same(&plan, &folder) && fs::read_dir(&made).unwrap().count() == 1);
        }
        // One that is right is not touched.
        let time = || fs::metadata(folder.join("luma.json")).unwrap().modified().unwrap();
        let before = time();
        write(&plan, &made).unwrap();
        assert_eq!(time(), before);
        fs::remove_dir_all(made.ancestors().nth(2).unwrap()).unwrap();
    }
}
