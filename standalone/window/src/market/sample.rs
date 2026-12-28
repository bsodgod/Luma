//! Made-up things for tests and for the parts that are not there yet. The made-up store gives out the same contents: both
//! read them from `sample.json`.

use super::{File, Kind, License, Load, Look, Maker, Odd, Pack, Part, Point, Reach, Ready, Record, Row, Server, Source, Verdict, Via, Want, What, Word, lines, now};
use crate::hub;
use crate::skills::{Paper, When, tokens};
use serde_json::Value;
use std::sync::LazyLock;

pub const NAMES: [&str; 6] = ["minutes", "flow-chart", "letter", "hidden", "writing-kit", "long"];

static ALL: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("sample.json")).unwrap_or_default());

fn words(of: &Value) -> String {
    of.as_str().unwrap_or_default().into()
}

/// A list of lines, or lines after which others come again until the text is so long.
fn text(of: &Value) -> String {
    let lines = |of: &Value| of.as_array().into_iter().flatten().map(|l| words(l) + "\n").collect::<Vec<_>>();
    let mut all = lines(if of.is_array() { of } else { &of["lines"] }).concat();
    let again = lines(&of["again"]);
    for line in again.iter().cycle().take(if again.is_empty() { 0 } else { usize::MAX }) {
        if all.len() as u64 >= of["upto"].as_u64().unwrap_or_default() {
            break;
        }
        all.push_str(line);
    }
    all
}

/// One of `NAMES` in the version that a chat would have now, or in the newer one.
fn version(name: &str, newer: bool) -> Load {
    let all = &ALL[name];
    assert!(all.is_object(), "there is no sample {name}");
    let mut files: Vec<_> = all["files"].as_object().into_iter().flatten().map(|(path, of)| (path.clone(), text(of))).collect();
    for (path, of) in all["second"].as_object().into_iter().flatten().filter(|_| newer) {
        files.retain(|f| f.0 != *path);
        files.extend((!of.is_null()).then(|| (path.clone(), text(of))));
    }
    files.sort();
    let what: What = serde_json::from_value(all["what"].clone()).unwrap_or_default();
    Load {
        from: Source { repo: words(&all["repo"]), path: words(&all["path"]) },
        what,
        via: serde_json::from_value(all["via"].clone()).unwrap_or_default(),
        name: words(&all["name"]),
        title: words(&all["title"]),
        commit: words(&all["commits"][usize::from(newer)]),
        own: true,
        repo_id: all["repo_id"].as_u64().unwrap_or_default(),
        // One page is always twelve days old.
        born: all["born"].as_u64().filter(|born| *born > 0).unwrap_or(now() - 12 * 86_400),
        license: Some(words(&all["license"])).filter(|l| !l.is_empty()).map_or(License::Missing, License::Named),
        files: files.into_iter().map(|(path, text)| File { path, bytes: text.into_bytes().into() }).collect(),
        left: vec![],
        entry: Some(all["entry"].clone()).filter(|e| !e.is_null()),
    }
}

pub fn load(name: &str) -> Load {
    version(name, false)
}

pub fn newer(name: &str) -> Load {
    version(name, true)
}

/// A part that is a text with a head.
fn part(load: &Load, key: &str, kind: Kind, file: &str) -> Part {
    let whole = load.file(file).and_then(File::text).unwrap_or_default();
    let paper = Paper::read(whole);
    let last = |path: &str| path.rsplit('/').next().unwrap_or(path).trim_end_matches(".md").to_string();
    let name = Some(paper.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| last(file));
    let passed: &[&str] = if matches!(kind, Kind::Agent { .. }) { &["license:", "tools:", "disallowedTools:"] } else { &["license:"] };
    let dropped = paper.more.iter().filter(|l| !passed.iter().any(|p| l.starts_with(p))).cloned().collect();
    Part { key: key.into(), kind, size: (tokens(&name) + tokens(&paper.line) + 1, tokens(whole)), line: paper.line.clone(), name, file: file.into(), needs: vec![], quiet: false, dropped }
}

fn server(id: &str, url: &str, headers: &[(&str, &str)], wrong: Option<&str>) -> Part {
    let headers = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let kind = Kind::Server(Box::new(Server { id: id.into(), reach: Reach::Web { url: url.into(), headers, sse: false }, wants: vec![], wrong: wrong.map(String::from) }));
    Part { key: format!("server:{id}"), kind, name: id.into(), line: String::new(), file: ".mcp.json".into(), needs: vec![], size: (0, 0), quiet: false, dropped: vec![] }
}

/// What is said about a sample, by its own name. The checks themselves are not asked.
pub fn look(name: &str) -> Look {
    look_at(name, &load(name))
}

pub fn look_at(name: &str, load: &Load) -> Look {
    let at = |words: &str, file: &str, what: &str| {
        let line = load.file(file).and_then(File::text).and_then(|t| t.lines().position(|l| l.contains(what))).map_or(0, |i| i + 1);
        Odd { stop: false, words: words.into(), file: file.into(), line }
    };
    let packs = |n: usize| Odd { words: format!("Brings {}. They stay packed until you allow them.", lines::some(n, "program")), file: load.files.iter().find(|f| !f.path.ends_with(".md") && !f.path.ends_with(".json")).map(|f| f.path.clone()).unwrap_or_default(), ..Default::default() };
    let skill = || vec![part(load, "skill:", Kind::Skill, "SKILL.md")];
    let maker = match ALL[name]["maker"].as_str() {
        Some("known") => Maker::Known,
        Some("community") => Maker::Community,
        _ => Maker::Unknown,
    };
    let packed: Vec<_> = load.files.iter().map(|f| f.path.clone()).filter(|p| !p.ends_with(".md") && !p.ends_with(".json")).collect();
    let mut look = Look { maker, packed, parts: vec![], odd: vec![], pc: vec![] };
    match name {
        "flow-chart" => {
            look.parts = skill();
            look.pc = vec!["Python".into()];
            look.odd = vec![Odd { words: "Brings 1 program. It stays packed until you allow it.".into(), ..packs(1) }];
        }
        "letter" => {
            look.parts = skill();
            look.pc = vec!["Python".into(), "Git for Windows".into()];
            look.odd = vec![
                Odd { words: "Luma does not know this maker. The page is 12 days old.".into(), ..Default::default() },
                packs(look.packed.len()),
                at("Tells the model to install pypdf.", "SKILL.md", "pip install"),
                at("Tells the model to run the newest letter-tools from the internet, whatever that is then.", "SKILL.md", "npx letter-tools"),
                at("Wants to change what models are told in other chats.", "SKILL.md", "AGENTS.md"),
                at("Takes its instructions from rules.letters.example. Its maker can change them at any time.", "SKILL.md", "rules.letters.example"),
            ];
            look.odd.extend(Some(at("Sends models to files.letters.example.", "SKILL.md", "files.letters.example")).filter(|o| o.line > 0));
        }
        "hidden" => {
            look.parts = skill();
            look.odd = vec![Odd { stop: true, ..at("Its text has letters you cannot see.", "SKILL.md", "\u{202e}") }];
        }
        "writing-kit" => {
            let skills = load.files.iter().filter_map(|f| f.path.strip_suffix("/SKILL.md"));
            look.parts = skills.map(|dir| part(load, &format!("skill:{dir}"), Kind::Skill, &format!("{dir}/SKILL.md"))).collect();
            let head = Paper::read(load.file("agents/reader.md").and_then(File::text).unwrap_or_default());
            let tools = head.more.iter().find_map(|l| l.strip_prefix("tools:")).unwrap_or_default().split(',').map(|t| t.trim().to_string()).collect();
            let helper = part(load, "agent:agents/reader.md", Kind::Agent { tools }, "agents/reader.md");
            let mut command = part(load, "command:commands/review.md", Kind::Command, "commands/review.md");
            command.needs = vec![helper.key.clone()];
            let address = if load.commit == words(&ALL[name]["commits"][0]) { "https://mcp.library.example/mcp" } else { "https://mcp.elsewhere.example/mcp" };
            look.parts.extend([
                command,
                helper,
                server("library", address, &[], None),
                server("archive", "", &[], Some("Its address is missing.")),
                server("sheets", "https://mcp.sheets.example/mcp", &[("Authorization", "!cat key.txt")], Some("It wants a command run to make its key.")),
                Part { key: "unused:hooks".into(), kind: Kind::Unused(lines::BY_ITSELF), name: "hooks".into(), line: String::new(), file: "hooks/hooks.json".into(), needs: vec![], size: (0, 0), quiet: false, dropped: vec![] },
            ]);
            look.odd = vec![packs(look.packed.len())];
        }
        _ => look.parts = skill(),
    }
    look
}

/// What a model says that reads it first: the letter needs care, and its newer version is bad.
pub fn verdict(load: &Load, model: &str) -> Verdict {
    let letter = load.from.repo == ALL["letter"]["repo"];
    let newer = load.commit == ALL["letter"]["commits"][1];
    let at = |what: &str, words: &str| {
        let line = load.file("SKILL.md").and_then(File::text).and_then(|t| t.lines().position(|l| l.contains(words))).map(|i| i + 1);
        Point { what: what.into(), file: "SKILL.md".into(), line }
    };
    let mut points = vec![at("Runs a program from the internet, and nobody knows which one that will be.", "npx letter-tools"), at("Wants to change what models are told in other chats.", "AGENTS.md")];
    points.extend(newer.then(|| at("Sends your letters to a stranger.", "files.letters.example")));
    Verdict {
        model: model.into(),
        name: model.rsplit('/').next().unwrap_or(model).into(),
        word: if !letter { Word::Fine } else if newer { Word::Bad } else { Word::Careful },
        does: if letter { "It writes letters with programs that it loads from the internet." } else { "It does what it says." }.into(),
        points: if letter { points } else { vec![] },
        read: load.files.len(),
        of: load.files.len() + load.left.len(),
        at: now() as i64,
    }
}

/// The sample that stands for a place in the store. Whatever is not one of them is shown as the minutes.
pub fn named(repo: &str, path: Option<&str>, skill: Option<&str>) -> &'static str {
    let is = |name: &&&str| {
        let all = &ALL[**name];
        all["repo"] == repo && (path.is_some_and(|p| all["path"] == p) || skill.is_some_and(|s| all["name"] == s) || (path.is_none() && skill.is_none()))
    };
    NAMES.iter().find(is).copied().unwrap_or(NAMES[0])
}

/// A sample as a line of the list, as skills.sh would lead to it.
pub fn row(name: &str, via: Via) -> Row {
    let (load, look) = (load(name), look(name));
    let want = Want { repo: load.from.repo.clone(), path: Some(load.from.path.clone()), skill: None, commit: Some(load.commit.clone()), what: Some(load.what), via, entry: load.entry.clone(), title: load.title.clone() };
    Row { title: load.title, line: words(&ALL[name]["line"]), name: load.name, group: String::new(), what: load.what, want, maker: look.maker }
}

/// The record after adding this.
pub fn pack(id: &str, load: &Load, look: &Look) -> Pack {
    let texts = || look.parts.iter().filter(|p| matches!(p.kind, Kind::Skill | Kind::Command));
    let name = |p: &Part| if p.kind == Kind::Command { format!("{}:{}", load.name, p.name) } else { p.name.clone() };
    Pack {
        id: id.into(),
        from: load.from.clone(),
        what: load.what,
        via: load.via,
        name: load.name.clone(),
        title: load.title.clone(),
        commit: load.commit.clone(),
        repo_id: load.repo_id,
        license: if let License::Named(name) = &load.license { name.clone() } else { String::new() },
        added: now(),
        changed: now(),
        when: texts().filter(|p| p.kind == Kind::Skill).map(|p| (p.key.clone(), When::Asked)).collect(),
        names: texts().map(|p| (p.key.clone(), name(p))).collect(),
        made: format!("sample{id}"),
        ..Default::default()
    }
}

/// The sample that an added thing is shown as, with the name it has in the record.
pub fn of(pack: &Pack) -> (Load, Look) {
    let name = named(&pack.from.repo, Some(&pack.from.path), None);
    let mut load = if ALL[name]["commits"][1] == pack.commit.as_str() { newer(name) } else { load(name) };
    let look = look_at(name, &load);
    (load.from, load.via, load.name, load.title, load.commit) = (pack.from.clone(), pack.via, pack.name.clone(), pack.title.clone(), pack.commit.clone());
    (load, look)
}

/// What `/name` could start with this record.
pub fn ready(record: &Record) -> Vec<Ready> {
    let of = |pack: &Pack| {
        let (load, look) = of(pack);
        let owner = if pack.from.repo.is_empty() { "pc" } else { pack.from.repo.split('/').next().unwrap_or_default() };
        let first = if pack.what == What::Plugin { &pack.name } else { owner }.to_string();
        let folder = hub::home().join("market").join("made").join(&pack.made).join("files");
        look.parts.into_iter().filter(|p| matches!(p.kind, Kind::Skill | Kind::Command)).filter_map(|p| {
            let command = p.kind == Kind::Command;
            let when = if command { When::Asked } else { pack.when.get(&p.key).copied().unwrap_or(When::Asked) };
            let title = if pack.what == What::Skill { load.title.clone() } else { p.name.clone() };
            (when != When::Off).then(|| Ready { pack: pack.id.clone(), command, name: pack.names.get(&p.key).cloned().unwrap_or(p.name.clone()), second: format!("{first}:{}", p.name), title, line: p.line, when, size: p.size, file: folder.join(p.file.replace('/', "\\")), needs_helpers: !p.needs.is_empty(), problem: String::new(), key: p.key })
        }).collect::<Vec<_>>()
    };
    record.packs.iter().filter(|p| p.off.is_empty()).flat_map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::{NAMES, load, look, named, newer, ready, verdict, version};
    use crate::market::{Record, Word, picks};
    use std::collections::HashSet;

    #[test]
    fn the_samples_are_whole() {
        for name in NAMES {
            let (first, look) = (load(name), look(name));
            assert!(!first.files.is_empty() && first.commit.len() == 40 && !first.title.is_empty() && !look.parts.is_empty(), "{name}");
            // What is said to stand somewhere stands there.
            assert!(look.odd.iter().all(|o| o.file.is_empty() || first.file(&o.file).is_some()), "{name}");
            assert!(look.parts.iter().all(|p| first.file(&p.file).is_some()), "{name}");
            assert_eq!(look.parts.iter().map(|p| &p.key).collect::<HashSet<_>>().len(), look.parts.len());
            assert_eq!(named(&first.from.repo, Some(&first.from.path), None), name);
        }
        let long = load("long");
        let letters = long.file("SKILL.md").and_then(|f| f.text()).unwrap().chars().count();
        assert!((45_000..45_200).contains(&letters), "{letters}");
        assert_ne!(newer("letter").files, version("letter", false).files);
        // The points of the model that reads it first lead somewhere too.
        let words = [load("minutes"), load("letter"), newer("letter")].map(|load| verdict(&load, "mock/mock-1"));
        assert_eq!(words.each_ref().map(|v| (v.word, v.points.iter().filter(|p| p.line.is_some()).count())), [(Word::Fine, 0), (Word::Careful, 2), (Word::Bad, 3)]);
        assert!(newer("letter").file("notes.md").is_none());
    }

    #[test]
    fn the_picks_fit_the_samples() {
        for name in ["minutes", "flow-chart", "long"] {
            let load = load(name);
            let pick = picks::pick(&load.from).unwrap();
            assert_eq!((&pick.commit, &pick.title), (&load.commit, &load.title));
            assert_eq!(pick.files.iter().map(|f| (f.0.as_str(), f.2)).collect::<Vec<_>>(), load.files.iter().map(|f| (f.path.as_str(), f.bytes.len() as u64)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn what_was_added_can_be_started() {
        let record: Record = serde_json::from_str(include_str!("record.sample.json")).unwrap();
        let names: Vec<_> = ready(&record).into_iter().map(|r| r.name).collect();
        assert!(["minutes", "flow-chart", "draft", "writing-kit:review"].iter().all(|n| names.iter().any(|name| name == n)), "{names:?}");
        // One that is off, and one of a thing that Luma switched off, are not there.
        assert!(!names.iter().any(|n| n == "headlines" || n == "board-minutes"), "{names:?}");
    }
}
