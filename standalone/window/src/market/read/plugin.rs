//! A plugin: its card, and the folders that each maker's tool looks into. Many tools have one, and they differ little.

use super::{Found, MAIN, OUTSIDE, begins, said, servers, text, tools};
use crate::market::plain::seen;
use crate::market::{File, Kind, Load, Part, lines, names};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

const STANDARD: &str = "https://agent-plugins.org/schemas/";
/// Where a card lies, in the order in which they count.
const CARDS: [&str; 6] = ["plugin.json", ".claude-plugin/plugin.json", ".codex-plugin/plugin.json", ".cursor-plugin/plugin.json", ".github/plugin/plugin.json", ".plugin/plugin.json"];
const SERVER: &str = "a language server";
const RULES: &str = "rules for every chat";
const STYLES: &str = "ways of writing";
const SETTINGS: &str = "settings it asks for";
/// What Luma has no use for: how it is called in the key, the names of the files or folders, those in the card, and the
/// words for the page.
const UNUSED: [(&str, &[&str], &[&str], &str); 11] = [
    ("app", &[".app.json"], &[], SETTINGS),
    ("bin", &["bin/"], &[], lines::BY_ITSELF),
    ("extensions", &["extensions/"], &["extensions"], lines::BY_ITSELF),
    ("hooks", &["hooks/", "hooks.json"], &["hooks"], lines::BY_ITSELF),
    ("lsp", &[".lsp.json", "lsp.json", "lsp.yaml", "lsp.yml", "lsp.toml"], &["lspServers"], SERVER),
    ("monitors", &["monitors/", "monitors.json"], &["monitors"], lines::BY_ITSELF),
    ("output-styles", &["output-styles/"], &["outputStyles"], STYLES),
    ("rules", &["rules/"], &["rules"], RULES),
    ("settings", &[], &["userConfig"], SETTINGS),
    ("themes", &["themes/"], &["themes"], STYLES),
    ("tools", &["tools/"], &[], lines::BY_ITSELF),
];

/// What its maker says of it: in its card, and in the list it stands in.
pub struct Card<'a> {
    pub load: &'a Load,
    /// Where the card lies, or "".
    pub file: &'a str,
    own: Value,
}

impl<'a> Card<'a> {
    fn read(load: &'a Load, found: &mut Found) -> Self {
        for file in CARDS.iter().filter_map(|path| load.file(path)) {
            let card = file.text().and_then(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok()).filter(Value::is_object);
            let standard = |card: &Value| card["$schema"].as_str().is_some_and(|schema| schema.starts_with(STANDARD));
            match card {
                // In the root lies much that has this name.
                Some(card) if file.path == CARDS[0] && !standard(&card) => {}
                Some(own) => return Self { load, file: &file.path, own },
                None if file.path == CARDS[0] => {}
                None => found.say("Its card cannot be read.", &file.path),
            }
        }
        Self { load, file: "", own: Value::Null }
    }

    /// What the card says under this name, else the list.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.own.get(name).filter(|own| !own.is_null()).or_else(|| self.listed(name))
    }

    fn listed(&self, name: &str) -> Option<&Value> {
        self.load.entry.as_ref().and_then(|entry| entry.get(name)).filter(|said| !said.is_null())
    }
}

/// The paths that a card names, from the plugin's folder. One that leads out of it is said and left out.
pub fn paths(said: Option<&Value>, file: &str, found: &mut Found) -> Vec<String> {
    let all: Vec<&str> = match said {
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(all)) => all.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    let mut inside = vec![];
    for path in all {
        let short = path.trim().trim_start_matches("${CLAUDE_PLUGIN_ROOT}/").trim_start_matches("./").trim_end_matches('/');
        let drive = short.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && short.as_bytes().get(1) == Some(&b':');
        if short.starts_with('/') || drive || short.contains("..") || short.contains('\\') {
            let words: String = seen(path).chars().take(80).collect();
            found.say(format!("{OUTSIDE}{words}."), file);
        } else {
            inside.push(if short == "." { String::new() } else { short.into() });
        }
    }
    inside
}

/// Whether a file is this path or lies below it.
fn below<'a>(file: &'a str, path: &str) -> Option<&'a str> {
    if path.is_empty() { Some(file) } else { file.strip_prefix(path)?.strip_prefix('/') }
}

/// A path and each folder above it, up to the plugin's own, which is "".
fn up(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(path), |path| (!path.is_empty()).then(|| path.rsplit_once('/').map_or("", |(folder, _)| folder)))
}

/// The texts that one of these paths leads to, each with the name that it has below the first of them.
fn texts<'a>(load: &'a Load, paths: &[String]) -> BTreeMap<&'a str, (String, &'a File)> {
    let mut places = HashMap::new();
    for (i, path) in paths.iter().enumerate() {
        places.entry(path.as_str()).or_insert(i);
    }
    let named = |file: &'a File| {
        let place = up(&file.path).filter(|path| places.contains_key(path)).min_by_key(|path| places[path])?;
        let name = below(&file.path, "commands").or_else(|| below(&file.path, place)).unwrap_or(names::last(&file.path));
        Some((file.path.as_str(), (name.rsplit_once('.').map_or(name, |(name, _)| name).replace('/', "-"), file)))
    };
    load.files.iter().filter(|file| ["md", "markdown"].contains(&names::end(&file.path).as_str())).filter_map(named).collect()
}

pub fn read(load: &Load, found: &mut Found) {
    let card = Card::read(load, found);
    skills(&card, found);
    // What a card names takes the place of these folders.
    let mut named = |name: &str, folder: &str| match card.get(name) {
        Some(said) => texts(load, &paths(Some(said), card.file, found)),
        None => texts(load, &[folder.to_string()]),
    };
    let (commands, agents) = (named("commands", "commands"), named("agents", "agents"));
    for (path, (name, file)) in commands {
        found.parts.extend(text(format!("command:{path}"), Kind::Command, &name, file).map(|(part, _)| part));
    }
    let before = found.parts.len();
    let mut unused = helpers(agents, found);
    let helpers: Vec<_> = found.parts[before..].iter().map(|p| (p.key.clone(), p.name.clone())).collect();
    for part in found.parts[..before].iter_mut().filter(|_| !helpers.is_empty()) {
        part.needs = named_in(load.file(&part.file).and_then(File::text).unwrap_or_default(), &helpers);
    }
    servers::read(&card, found);
    unused.extend(UNUSED.iter().filter_map(|(key, files, said, words)| {
        let file = load.files.iter().map(|f| f.path.as_str()).filter(|path| files.iter().any(|at| if at.ends_with('/') { path.starts_with(at) } else { path == at })).min();
        let file = file.or_else(|| said.iter().any(|name| card.get(name).is_some_and(filled)).then_some(card.file));
        let file = file.or_else(|| (*key == "extensions").then(|| extends(load)).flatten())?;
        Some(nothing(format!("unused:{key}"), key, file, words))
    }));
    found.parts.extend(unused);
}

fn skills(card: &Card, found: &mut Found) {
    let mut places = HashSet::from(["skills".to_string()]);
    for said in [card.own.get("skills"), card.listed("skills")] {
        places.extend(paths(said, card.file, found));
    }
    let main = |file: &&File| names::is(&file.path, MAIN);
    let there = |path: &str| path.eq_ignore_ascii_case(MAIN) || up(path).any(|path| places.contains(path));
    let mut all: Vec<_> = card.load.files.iter().filter(main).filter(|file| there(&file.path)).map(|file| (file.path.rsplit_once('/').map_or("", |(folder, _)| folder), file)).collect();
    all.sort_by_key(|(folder, file)| (*folder, file.path.as_str()));
    all.dedup_by_key(|(folder, _)| *folder);
    for (folder, file) in all {
        let called = if folder.is_empty() { &card.load.name } else { names::last(folder) };
        found.skill(format!("skill:{folder}"), called, file);
    }
}

/// The helpers go to the parts. Those without a head come back, for nothing says what they are for.
fn helpers(files: BTreeMap<&str, (String, &File)>, found: &mut Found) -> Vec<Part> {
    let mut unused = vec![];
    for (path, (_, file)) in files {
        let called = names::last(path).rsplit_once('.').map_or(path, |(name, _)| name);
        let Some((mut part, paper)) = text(format!("agent:{path}"), Kind::Agent { tools: vec![] }, called, file) else { continue };
        if paper.name.is_empty() && paper.line.is_empty() && !paper.more.iter().any(|line| begins(line).is_some()) {
            unused.push(nothing(part.key, path, path, "file without a head"));
            continue;
        }
        let (tools, whole) = allowed(&paper.more);
        part.kind = Kind::Agent { tools };
        if !whole {
            found.say("Forbids its helper some tools, and Luma cannot pass that on.", path);
        }
        found.parts.push(part);
    }
    unused
}

/// The tools that a helper may use, none for all, and whether that is all its head says of them.
fn allowed(more: &[String]) -> (Vec<String>, bool) {
    let list = |name: &str| said(more, name).map(|list| tools(&list));
    let named = list("tools").filter(|all| !all.iter().any(|tool| tool == "*"));
    let forbidden = ["disallowedTools", "disallowed-tools", "disallowed_tools"].into_iter().filter_map(list).flatten().collect::<Vec<_>>();
    let base = |tool: &str| tool.split('(').next().unwrap_or(tool).to_string();
    let Some(named) = named else { return (vec![], forbidden.is_empty()) };
    let left: Vec<_> = named.iter().filter(|tool| !forbidden.contains(tool) && !forbidden.contains(&base(tool))).cloned().collect();
    // Of `Bash` some commands can be forbidden. No tools left would mean all of them.
    let part = forbidden.iter().any(|not| not.contains('(') && left.iter().any(|tool| base(tool) == base(not)));
    let none = left.is_empty();
    (left, !part && !none)
}

fn nothing(key: String, name: &str, file: &str, words: &'static str) -> Part {
    Part { key, kind: Kind::Unused(words), name: name.into(), line: String::new(), file: file.into(), needs: vec![], size: (0, 0), quiet: false, dropped: vec![] }
}

/// `{}` and `[]` say that there is nothing.
fn filled(said: &Value) -> bool {
    match said {
        Value::Array(all) => !all.is_empty(),
        Value::Object(all) => !all.is_empty(),
        Value::String(text) => !text.trim().is_empty(),
        other => !other.is_null() && *other != Value::Bool(false),
    }
}

/// OMP loads programs that a package.json names under `omp`.
fn extends(load: &Load) -> Option<&str> {
    let file = load.file("package.json")?;
    let card: Value = serde_json::from_str(file.text()?).ok()?;
    card.get("omp").is_some_and(filled).then_some(&file.path)
}

/// The keys of those helpers whose names stand in a text as words of their own. Each name of several words means another
/// way through the text, so only some of these are looked for.
fn named_in(text: &str, helpers: &[(String, String)]) -> Vec<String> {
    const MOST: usize = 20;
    let part = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    let words: HashSet<_> = text.split(|c| !part(c)).collect();
    let long: Vec<_> = helpers.iter().filter(|(_, name)| !name.chars().all(part)).take(MOST).collect();
    let stands = |name: &str| text.match_indices(name).any(|(at, _)| !text[..at].ends_with(part) && !text[at + name.len()..].starts_with(part));
    helpers.iter().filter(|helper| !helper.1.is_empty() && (words.contains(helper.1.as_str()) || long.contains(helper) && stands(&helper.1))).map(|(key, _)| key.clone()).collect()
}
