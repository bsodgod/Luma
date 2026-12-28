//! The lists behind "More…": one of skills that many people wrote, and two of plugins. Each is one file of a repository at
//! a version that Luma fixed, so it is loaded once and kept. It says where its things lie, and nobody asks again who made
//! them. So its sum has to fit each time it is read, also from the disk.

use super::wire::{Errand, Slot, Wanted, git_sum, is_commit, is_repo, lists, run};
use super::{List, Maker, Reply, Row, Rows, Trouble, Via, Want, What, known, picks, plain};
use crate::{Luma, keep};
use futures::FutureExt as _;
use gpui_kit::*;
use serde_json::Value;

/// Fewer than this are not the list of the community, but something else in its place.
const ENOUGH: usize = 100;
/// So many letters of what a thing does stand in its row.
const LINE: usize = 120;

impl Luma {
    /// The list "community", "work" or "official". What Luma cannot load is counted in `left`.
    pub fn market_list(&mut self, list: &'static str, cx: &mut Context<Self>) -> Reply<Rows> {
        if let Some(rows) = self.parts.market.wire.lists.get(list) {
            return futures::future::ready(Ok(rows.clone())).boxed_local();
        }
        run(self, Slot::Rest, cx, async move |mut errand| list_of(&mut errand, list).await)
    }
}

/// A list from memory, from the disk, or from GitHub.
pub(super) async fn list_of(errand: &mut Errand, id: &'static str) -> Result<Rows, Trouble> {
    if let Some(rows) = errand.wire(|wire| wire.lists.get(id).cloned())? {
        return Ok(rows);
    }
    let list = picks::lists().iter().find(|l| l.id == id).ok_or(Trouble::Gone)?;
    let differs = || Trouble::Differs(list.path.clone());
    // Nothing is taken over without a sum.
    if list.sha.is_empty() {
        return Err(differs());
    }
    let end = list.path.rsplit('.').next().unwrap_or_default();
    let file = lists().join(format!("{id}-{}.{end}", list.commit.get(..12).unwrap_or(&list.commit)));
    let there = file.clone();
    let kept = errand.behind(move || std::fs::read(there).ok().filter(|bytes| git_sum(bytes) == list.sha)).await;
    let bytes = match kept {
        Some(bytes) => bytes,
        None => {
            let wanted = Wanted { path: list.path.clone(), sha: list.sha.clone(), size: None, spare: false };
            let bytes = errand.files(&list.repo, &list.commit, &[wanted]).await?.pop().flatten().ok_or_else(differs)?;
            errand.behind(move || {
                let good = git_sum(&bytes) == list.sha;
                if good {
                    // Without it the list is only loaded again next time.
                    let _ = keep::write(&file, &bytes);
                }
                good.then_some(bytes)
            }).await.ok_or_else(differs)?
        }
    };
    let rows = errand.behind(move || read(list, std::str::from_utf8(&bytes).ok()?)).await.ok_or(Trouble::Strange(super::Site::GitHub))?;
    errand.wire(|wire| wire.lists.insert(id, rows.clone()))?;
    Ok(rows)
}

fn read(list: &List, text: &str) -> Option<Rows> {
    if list.id == "community" { skills(text, list).filter(|rows| rows.all.len() >= ENOUGH) } else { plugins(text, &list.repo, &list.commit) }
}

/// The table in the community's list. Its rows look like this:
/// ``| [minutes](../skills/minutes/SKILL.md)<br />`gh skills install …` | Makes minutes. Use when … | None |``
fn skills(text: &str, list: &List) -> Option<Rows> {
    let mut rows = Rows::default();
    for line in text.lines().filter(|l| l.starts_with("| [")) {
        match skill(line, list) {
            Some(row) => rows.all.push(row),
            None => rows.left += 1,
        }
    }
    Some(rows)
}

fn skill(line: &str, list: &List) -> Option<Row> {
    let cells = cells(line);
    let (_, name) = cells.get(1)?.split_once('[')?;
    let (name, link) = name.split_once("](")?;
    let path = resolve(list.path.rsplit_once('/').map_or("", |(folder, _)| folder), link.split_once(')')?.0)?;
    let (folder, file) = path.rsplit_once('/')?;
    if !file.eq_ignore_ascii_case("SKILL.md") || name.is_empty() || plain::hidden_in(name) {
        return None;
    }
    let (title, line) = (titled(name), first(cells.get(2)?));
    let want = Want { repo: list.repo.clone(), path: Some(folder.into()), commit: Some(list.commit.clone()), what: Some(What::Skill), via: Via::List, title: title.clone(), ..Default::default() };
    Some(Row { group: group(name, &line).into(), title, line, name: name.into(), what: What::Skill, want, maker: Maker::Community })
}

/// The cells of a line of a table. `\|` is a part of the text.
fn cells(line: &str) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut letters = line.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '\\' if letters.peek() == Some(&'|') => cells.last_mut().into_iter().for_each(|cell| cell.extend(letters.next())),
            '|' => cells.push(String::new()),
            _ => cells.last_mut().into_iter().for_each(|cell| cell.push(c)),
        }
    }
    cells
}

/// The plugins of a `marketplace.json` that lie in a folder of the same repository, or in another one at a fixed version.
/// All others are counted: those from a package or a program, without a version, or on another site.
pub(super) fn plugins(text: &str, repo: &str, commit: &str) -> Option<Rows> {
    let whole: Value = serde_json::from_str(text).ok()?;
    let mut rows = Rows::default();
    for entry in whole["plugins"].as_array()? {
        match plugin(entry, repo, commit) {
            Some(row) => rows.all.push(row),
            None => rows.left += 1,
        }
    }
    Some(rows)
}

fn plugin(entry: &Value, repo: &str, commit: &str) -> Option<Row> {
    let (name, source) = (entry["name"].as_str().filter(|n| !n.is_empty() && !plain::hidden_in(n))?, &entry["source"]);
    let (repo, path, commit) = match source.as_str() {
        Some(folder) => (repo.to_string(), resolve("", folder)?, commit.to_string()),
        None => {
            let at = match source["source"].as_str()? {
                "url" | "git-subdir" => source["url"].as_str()?,
                "github" => source["repo"].as_str()?,
                _ => return None,
            };
            let commit = source["sha"].as_str().or(source["commit"].as_str()).filter(|c| is_commit(c))?;
            (whose(at)?, resolve("", source["path"].as_str().unwrap_or_default())?, commit.into())
        }
    };
    let maker = known::maker(&repo);
    if maker == Maker::Blocked {
        return None;
    }
    let shown = entry["displayName"].as_str().map(str::trim).filter(|t| !t.is_empty() && !plain::hidden_in(t));
    let title = shown.map_or_else(|| titled(name), String::from);
    let want = Want { repo, path: Some(path), skill: None, commit: Some(commit), what: Some(What::Plugin), via: Via::List, entry: Some(entry.clone()), title: title.clone() };
    Some(Row { title, line: first(entry["description"].as_str().unwrap_or_default()), name: name.into(), group: String::new(), what: What::Plugin, want, maker })
}

/// The repository at GitHub that an address of Git leads to.
fn whose(url: &str) -> Option<String> {
    let path = url.strip_prefix("https://github.com/").unwrap_or(url).trim_end_matches('/');
    Some(path.strip_suffix(".git").unwrap_or(path).to_string()).filter(|repo| is_repo(repo))
}

/// A path as it is meant from a folder, without its dots. None if it leads out of the repository.
fn resolve(folder: &str, path: &str) -> Option<String> {
    if path.starts_with('/') || path.contains([':', '\\']) {
        return None;
    }
    let mut parts: Vec<_> = folder.split('/').filter(|p| !p.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// A name of a folder as words: "Risk list".
fn titled(name: &str) -> String {
    let words = name.replace(['-', '_'], " ");
    let mut letters = words.trim().chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The first sentence, or as much of it as there is room for.
fn first(text: &str) -> String {
    let text = text.replace("<br />", " ").replace(['`', '*'], "").split_whitespace().collect::<Vec<_>>().join(" ");
    let short = |before: &str| ["e.g", "i.e", "etc", "vs", "incl"].iter().any(|s| before.ends_with(s));
    let ends = text.match_indices(". ").find(|(at, _)| !short(&text[..*at]) && text[at + 2..].starts_with(|c: char| !c.is_lowercase()));
    let text = ends.map_or(text.as_str(), |(at, _)| &text[..=at]);
    if text.chars().count() <= LINE {
        return text.into();
    }
    let room: String = text.chars().take(LINE - 1).collect();
    format!("{}…", room.rsplit_once(' ').map_or(room.as_str(), |(whole, _)| whole).trim_end_matches([',', ';', ':']))
}

/// The groups of the first page, each with the words that lead to it. The first that fits counts, so what says most is first.
const GROUPS: [(&str, &[&str]); 5] = [
    ("Taking programs apart", &["binary", "binaries", "firmware", "disassembl", "decompil", "malware", "reverse", "ida", "ghidra"]),
    ("Numbers", &["table", "csv", "excel", "spreadsheet", "statistic", "number", "sums", "chart", "budget", "data", "dataset", "sql"]),
    ("Design", &["design", "ui", "ux", "image", "picture", "photo", "logo", "theme", "color", "colour", "diagram", "drawing", "poster", "css"]),
    ("Research", &["research", "source", "facts", "survey", "compare", "comparison", "study", "search", "risk", "interview", "review", "investigat"]),
    ("Writing", &["write", "writing", "draft", "document", "notes", "email", "letter", "newsletter", "summar", "minutes", "text", "blog", "post", "translat"]),
];

/// Where it stands among the groups. Its name says more than what it is said to do.
fn group(name: &str, line: &str) -> &'static str {
    let fits = |text: &str| {
        let words: Vec<_> = text.to_lowercase().split(|c: char| !c.is_alphanumeric()).map(String::from).collect();
        // A short word can begin many others, so it has to be the whole one, or that of several.
        let one = |word: &String, key: &str| if key.len() < 5 { word == key || word.strip_suffix('s') == Some(key) } else { word.starts_with(key) };
        GROUPS.iter().find(|(_, keys)| keys.iter().any(|key| words.iter().any(|word| one(word, key)))).map(|(group, _)| *group)
    };
    fits(name).or_else(|| fits(line)).unwrap_or("Other")
}

#[cfg(test)]
mod tests {
    use super::{ENOUGH, LINE, first, group, plugins, read, resolve, skills, titled};
    use crate::market::wire::{is_commit, is_repo};
    use crate::market::{List, Maker, Via, Want, What, picks};
    use serde_json::{Value, json};

    fn community() -> List {
        List { id: "community", repo: "a/b".into(), commit: "0".repeat(40), path: "docs/README.skills.md".into(), sha: String::new(), about: String::new() }
    }

    #[test]
    fn the_table_of_the_community_is_read() {
        let text = "# Skills\n\n| Name | Description | Bundled Assets |\n| ---- | ----------- | -------------- |\n\
            | [minutes](../skills/minutes/SKILL.md)<br />`gh skills install a/b minutes` | Turns notes into minutes. Use when somebody has notes. | None |\n\
            | [posts](../skills/posts/SKILL.md)<br />`gh skills install a/b posts` | Writes posts for a page \\| a feed. Use it. | `references/lengths.md` |\n\
            | [out](../../skills/out/SKILL.md) | Leads out. | None |\n\
            | [web](https://elsewhere.example/SKILL.md) | Leads away. | None |\n\
            | [half](../skills/half/SKILL.md\n\
            | [other](../skills/other/README.md) | Is no skill. | None |\n";
        let rows = skills(text, &community()).unwrap();
        assert_eq!(rows.left, 4);
        let row = &rows.all[0];
        assert_eq!((row.title.as_str(), row.name.as_str(), row.line.as_str(), row.group.as_str(), row.maker), ("Minutes", "minutes", "Turns notes into minutes.", "Writing", Maker::Community));
        assert_eq!(row.want, Want { repo: "a/b".into(), path: Some("skills/minutes".into()), commit: Some("0".repeat(40)), what: Some(What::Skill), via: Via::List, title: "Minutes".into(), ..Default::default() });
        assert_eq!(rows.all[1].line, "Writes posts for a page | a feed.");
        // A short one is not the list, but a page that says that something went wrong.
        assert_eq!(read(&community(), text), None);
        let long: String = (0..ENOUGH).map(|i| format!("| [a{i}](../skills/a{i}/SKILL.md) | Text. | None |\n")).collect();
        assert_eq!(read(&community(), &long).map(|r| (r.all.len(), r.left)), Some((ENOUGH, 0)));
    }

    #[test]
    fn a_list_of_plugins_is_read() {
        let sha = "a".repeat(40);
        let entry = |name: &str, source: Value| json!({ "name": name, "description": "Does it. Well.", "source": source });
        let at = |source: &str, place: &str, sha: &str| json!({ "source": source, (if source == "github" { "repo" } else { "url" }): place, "sha": sha });
        let list = vec![
            entry("risk-kit", "./kits/risk".into()),
            json!({ "name": "bare", "displayName": "Bare one", "source": "kits/bare" }),
            entry("root", "./".into()),
            entry("url", at("url", "https://github.com/o/n.git", &sha)),
            entry("url-path", json!({ "source": "url", "url": "https://github.com/o/n", "path": "./x", "sha": sha })),
            entry("part", json!({ "source": "git-subdir", "url": "https://github.com/o/n.git", "path": "plugins/y", "ref": "main", "sha": sha })),
            entry("hub", json!({ "source": "github", "repo": "o/n", "commit": sha })),
            // From here on Luma cannot look into them.
            entry("loose", json!({ "source": "url", "url": "https://github.com/o/n.git" })),
            entry("branch", at("github", "o/n", "main")),
            entry("other-site", at("url", "https://gitlab.com/o/n.git", &sha)),
            entry("npm", at("npm", "@a/b", &sha)),
            entry("command", json!({ "source": "command", "command": "make" })),
            entry("up", "../x".into()),
            entry("blocked", at("github", "sample-blocked/kit", &sha)),
            entry("un\u{200b}seen", "./x".into()),
            json!({ "source": "./x" }),
            "text".into(),
        ];
        let list = json!({ "plugins": list });
        let rows = plugins(&list.to_string(), "a/b", &"0".repeat(40)).unwrap();
        assert_eq!(rows.left, 10);
        let told: Vec<_> = rows.all.iter().map(|r| format!("{} · {}:{}@{}", r.title, r.want.repo, r.want.path.as_deref().unwrap_or("-"), &r.want.commit.as_ref().unwrap()[..1])).collect();
        assert_eq!(told, ["Risk kit · a/b:kits/risk@0", "Bare one · a/b:kits/bare@0", "Root · a/b:@0", "Url · o/n:@a", "Url path · o/n:x@a", "Part · o/n:plugins/y@a", "Hub · o/n:@a"]);
        assert_eq!((rows.all[0].line.as_str(), rows.all[0].what, rows.all[0].want.via), ("Does it.", What::Plugin, Via::List));
        assert_eq!(rows.all[0].want.entry, Some(entry("risk-kit", "./kits/risk".into())));
        assert_eq!([plugins("<html>", "a/b", ""), plugins("{}", "a/b", ""), plugins("{\"plugins\": 5}", "a/b", "")], [None, None, None]);
    }

    #[test]
    fn a_line_is_one_sentence_with_an_end() {
        assert_eq!(first("Reads files, e.g. Word files. Use it when you have some."), "Reads files, e.g. Word files.");
        assert_eq!(first("Works with node.js and v2.0 of it"), "Works with node.js and v2.0 of it");
        assert_eq!(first("**Bold** `code`<br />and more.\n"), "Bold code and more.");
        let long = first(&"word ".repeat(60));
        assert!(long.chars().count() <= LINE && long.ends_with("word…"), "{long}");
        assert!(first(&"ü".repeat(500)).chars().count() == LINE);
        assert_eq!([titled("risk-list"), titled("ünder_way"), titled("")], ["Risk list", "Ünder way", ""]);
    }

    #[test]
    fn each_skill_stands_in_one_group() {
        let of = [("minutes", ""), ("letter-draft", "Drafts a letter."), ("firmware-look", "Designs the look."), ("budget-sums", ""), ("poster-look", ""), ("quiet", "Finds sources for a claim."), ("build-guide", "Guides a build."), ("deploy", "Puts it on a server."), ("validate", "Checks it.")];
        assert_eq!(of.map(|(name, line)| group(name, line)), ["Writing", "Writing", "Taking programs apart", "Numbers", "Design", "Research", "Other", "Other", "Other"]);
    }

    #[test]
    fn a_path_stays_in_its_repository() {
        assert_eq!([resolve("docs", "../skills/a"), resolve("", "./a/./b/"), resolve("a", "b"), resolve("", "")], [Some("skills/a".into()), Some("a/b".into()), Some("a/b".into()), Some(String::new())]);
        assert_eq!([resolve("docs", "../../a"), resolve("", ".."), resolve("", "/a"), resolve("", "C:/a"), resolve("", "a\\..\\b")], [None, None, None, None, None]);
    }

    #[test]
    fn the_lists_of_the_picks_can_be_named() {
        assert!(picks::lists().iter().all(|l| is_repo(&l.repo) && is_commit(&l.commit) && l.sha.len() == 40));
    }
}
