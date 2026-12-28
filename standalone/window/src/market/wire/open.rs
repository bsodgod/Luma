//! Loading one thing: which version, which folder in it, all its files, and the terms that hold for them.

use super::address::is_commit;
use super::license::{self, Terms, words};
use super::place::{self, Place, Sign, Tree, join, last, sign};
use super::{Errand, Wanted};
use crate::market::{Entry, File, License, Load, Maker, Opened, Pick, Row, Source, Trouble, Via, Want, What, known, picks, plain, shelf};
use crate::skills::Paper;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The terms that lie above the folder of a thing go along under these two names. Nobody else may use them: a path of the
/// maker's own with dots in it is refused before.
pub const ABOVE: [&str; 2] = ["../LICENSE", "../NOTICE"];
/// A text with terms is not longer than this, in bytes.
const TEXT: u64 = 1_000_000;

pub async fn open(mut errand: Errand, want: Want) -> Result<Opened, Trouble> {
    let from = Source { repo: want.repo.clone(), path: want.path.clone().unwrap_or_default() };
    let pick = picks::pick(&from).filter(|p| want.path.is_some() && want.commit.as_ref().is_none_or(|c| *c == p.commit));
    if let Some(pick) = pick.filter(|p| !p.files.is_empty()) {
        return picked(errand, want, pick).await;
    }
    let at = pick.map(|p| &p.commit).or(want.commit.as_ref()).map_or("HEAD", String::as_str);
    // What Luma or one of its lists names at a fixed version needs no word of GitHub's on its repository.
    let fixed = pick.is_some() || (want.via == Via::List && is_commit(at));
    let tree = Arc::new(errand.tree(&want.repo, at).await?);
    let about = if fixed && !tree.moved { None } else { Some(errand.about(&want.repo).await?) };
    // Nobody would know a blocked maker by the new name of its account.
    let blocked = known::maker(&want.repo) == Maker::Blocked;
    let repo = about.as_ref().filter(|_| !blocked).map_or(&want.repo, |a| &a.full).clone();
    if tree.cut {
        return Err(Trouble::TooLarge(String::new()));
    }
    let mut listed = if want.path.is_none() && want.skill.is_none() { marketplace(&mut errand, &repo, &tree).await } else { BTreeMap::new() };
    let (all, wish, folders) = (tree.clone(), want.clone(), listed.keys().cloned().collect());
    let folder = match errand.behind(move || place::place(&all.entries, &wish, &folders)).await? {
        Place::One(folder) => folder,
        Place::Heads(heads) => by_head(&mut errand, &repo, &tree.commit, heads, want.skill.clone().unwrap_or_default()).await?,
        Place::Many(all) => {
            let rows = move || all.into_iter().map(|(folder, what)| row(&repo, &tree.commit, listed.get(&folder), folder, what, want.via)).collect();
            return Ok(Opened::Many(errand.behind(rows).await));
        }
    };
    let listed = listed.remove(&folder);
    let own = fixed || errand.own(&want.repo, &tree.commit).await?;
    // A plugin without a card is only known by whoever lists it.
    let (all, wish, at) = (tree.clone(), want.what.or(listed.as_ref().map(|row| row.what)), folder.clone());
    let (inside, what, terms) = errand.behind(move || {
        let inside = all.inside(&at);
        let what = wish.unwrap_or_else(|| place::kind(&inside));
        place::fits(&inside, what).map(|()| (inside, what, license::terms(&all.entries, &at)))
    }).await?;
    let files = load(&mut errand, &repo, &tree.commit, &folder, inside, &terms).await?;
    let entry = match (want.entry, pick, what) {
        (None, Some(pick), What::Plugin) => entry_of(&mut errand, pick).await,
        (entry, ..) => entry.or(listed.as_ref().and_then(|row| row.want.entry.clone())),
    };
    let name = itself(&files, what, &folder).unwrap_or_else(|| called(&repo, &folder));
    let title = match (pick, &listed) {
        (Some(pick), _) => pick.title.clone(),
        (None, Some(row)) => row.title.clone(),
        // The only skill of a repository stands in for one that is not there any more, but not under its title.
        _ if want.skill.is_some_and(|skill| !is_called(&skill, &name, &files)) => String::new(),
        _ => want.title,
    };
    // GitHub's word is about the text in the root of the newest version.
    let hub = about.as_ref().filter(|_| own && terms.at.is_empty()).and_then(|a| a.license.clone());
    let (stated, at, extra) = (pick.map(|p| p.license.clone()).filter(|l| !l.is_empty()), folder.clone(), entry.clone());
    let (files, license) = errand.behind(move || {
        let license = stated.map_or_else(|| licensed(&files, &terms, &at, hub.as_deref(), extra.as_ref()), License::Named);
        (files, license)
    }).await;
    Ok(Opened::One(Box::new(Load {
        title: if title.is_empty() { name.clone() } else { title },
        name,
        what,
        via: want.via,
        commit: tree.commit.clone(),
        own,
        repo_id: about.as_ref().map_or_else(|| known::number(&repo), |a| a.number),
        born: about.map_or(0, |a| a.born),
        from: Source { repo, path: folder },
        license,
        files,
        left: vec![],
        entry,
    })))
}

/// One of Luma's own picks. All its sums are known, so GitHub's lists are not asked for anything.
async fn picked(mut errand: Errand, want: Want, pick: &'static Pick) -> Result<Opened, Trouble> {
    let place = |path: &str| path.strip_prefix("../").map_or_else(|| join(&pick.path, path), String::from);
    let wanted: Vec<_> = pick.files.iter().map(|(path, sha, size)| Wanted { path: place(path), sha: sha.clone(), size: Some(*size), spare: false }).collect();
    let got = errand.files(&pick.repo, &pick.commit, &wanted).await?;
    let mut files: Vec<_> = pick.files.iter().zip(got).filter_map(|((path, ..), bytes)| Some(File { path: path.clone(), bytes: bytes?.into() })).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Opened::One(Box::new(Load {
        from: Source { repo: pick.repo.clone(), path: pick.path.clone() },
        what: What::Skill,
        via: want.via,
        name: called(&pick.repo, &pick.path),
        title: pick.title.clone(),
        commit: pick.commit.clone(),
        own: true,
        repo_id: known::number(&pick.repo),
        born: 0,
        license: Some(pick.license.clone()).filter(|l| !l.is_empty()).map_or(License::Unchecked, License::Named),
        files,
        left: vec![],
        entry: want.entry,
    })))
}

/// What a folder is called. The root is called like the repository.
fn called(repo: &str, folder: &str) -> String {
    last(if folder.is_empty() { repo } else { folder }).into()
}

/// The name that a thing has for itself. A plugin is called by it everywhere, and a repository is often called otherwise
/// than the skill in its root.
fn itself(files: &[File], what: What, folder: &str) -> Option<String> {
    let name = files.iter().find_map(|f| match (sign(&f.path)?, what) {
        (Sign::Plugin(""), What::Plugin) => serde_json::from_slice::<Value>(&f.bytes).ok()?["name"].as_str().map(String::from),
        (Sign::Skill(""), What::Skill) if folder.is_empty() => Some(heads(&f.bytes)),
        _ => None,
    })?;
    Some(name.trim()).filter(|name| !name.is_empty() && name.chars().count() <= 64 && !name.contains(char::is_control) && !plain::hidden_in(name)).map(String::from)
}

/// Whether two names of a skill are the same: "Meeting minutes" and "meeting-minutes".
fn alike(one: &str, other: &str) -> bool {
    let one = words(one);
    !one.is_empty() && one == words(other)
}

/// The name that a skill gives itself at its top.
fn heads(bytes: &[u8]) -> String {
    Paper::read(&String::from_utf8_lossy(bytes)).name
}

fn is_called(skill: &str, folder: &str, files: &[File]) -> bool {
    alike(skill, folder) || files.iter().any(|f| sign(&f.path) == Some(Sign::Skill("")) && alike(skill, &heads(&f.bytes)))
}

/// One of several things in a repository, with all that opens it.
fn row(repo: &str, commit: &str, listed: Option<&Row>, folder: String, what: What, via: Via) -> Row {
    let name = called(repo, &folder);
    let line = listed.map(|row| row.line.clone()).filter(|l| !l.is_empty()).unwrap_or_else(|| if folder.is_empty() { repo.into() } else { folder.clone() });
    let (title, entry) = listed.map_or((String::new(), None), |row| (row.title.clone(), row.want.entry.clone()));
    let want = Want { repo: repo.into(), path: Some(folder), skill: None, commit: Some(commit.into()), what: Some(what), via, entry, title: title.clone() };
    Row { title: if title.is_empty() { name.clone() } else { title }, line, name, group: String::new(), what, want, maker: known::maker(repo) }
}

/// What a marketplace file says of the folders of its own repository, by folder.
async fn marketplace(errand: &mut Errand, repo: &str, tree: &Arc<Tree>) -> BTreeMap<String, Row> {
    let Some(file) = tree.entries.iter().find(|e| e.path == ".claude-plugin/marketplace.json" && e.size <= 2 * TEXT) else { return BTreeMap::new() };
    let wanted = Wanted { path: file.path.clone(), sha: file.sha.clone(), size: Some(file.size), spare: false };
    let Ok(Some(Some(bytes))) = errand.files(repo, &tree.commit, &[wanted]).await.map(|mut all| all.pop()) else { return BTreeMap::new() };
    let (repo, tree) = (repo.to_string(), tree.clone());
    errand.behind(move || listed(&bytes, &repo, &tree)).await
}

fn listed(bytes: &[u8], repo: &str, tree: &Tree) -> BTreeMap<String, Row> {
    let rows = std::str::from_utf8(bytes).ok().and_then(|text| shelf::plugins(text, repo, &tree.commit)).unwrap_or_default().all;
    let here = |row: &Row| Some(row.want.path.clone()?).filter(|_| row.want.repo == repo && row.want.commit.as_ref() == Some(&tree.commit));
    let there = place::there(&tree.entries, rows.iter().filter_map(|row| here(row).and(row.want.path.as_deref())));
    // The first one that names a folder says what it is.
    rows.into_iter().rev().filter_map(|row| Some((here(&row).filter(|folder| there.contains(folder))?, row))).collect()
}

/// What the list of a picked plugin says of it. Without it the plugin has what its own card names.
async fn entry_of(errand: &mut Errand, pick: &Pick) -> Option<Value> {
    let rows = shelf::list_of(errand, picks::lists().iter().find(|l| l.id == pick.list)?.id).await.ok()?;
    rows.all.into_iter().find(|row| row.want.repo == pick.repo && row.want.path.as_ref() == Some(&pick.path))?.want.entry
}

/// The folder whose skill calls itself so at its top. Few folders are called otherwise than their skill.
async fn by_head(errand: &mut Errand, repo: &str, commit: &str, heads: Vec<Entry>, name: String) -> Result<String, Trouble> {
    let heads: Vec<_> = heads.into_iter().filter(|e| e.size <= TEXT).collect();
    let wanted: Vec<_> = heads.iter().map(|e| Wanted { path: e.path.clone(), sha: e.sha.clone(), size: Some(e.size), spare: false }).collect();
    let texts = errand.files(repo, commit, &wanted).await?;
    errand.behind(move || {
        let found = heads.iter().zip(texts).find(|(_, text)| text.as_ref().is_some_and(|bytes| alike(&name, &self::heads(bytes))));
        found.and_then(|(entry, _)| place::above(&entry.path).next().map(String::from)).ok_or(Trouble::Gone)
    }).await
}

/// The name that a text with terms gets if it lies above the folder.
fn above(entry: &Entry) -> String {
    ABOVE[usize::from(last(&entry.path).to_ascii_uppercase().starts_with("NOTICE"))].into()
}

/// All files of the folder, and the terms from above it.
async fn load(errand: &mut Errand, repo: &str, commit: &str, folder: &str, inside: Vec<Entry>, terms: &Terms) -> Result<Vec<File>, Trouble> {
    let (mut paths, mut wanted) = (vec![], vec![]);
    for entry in inside {
        wanted.push(Wanted { path: join(folder, &entry.path), sha: entry.sha, size: Some(entry.size), spare: false });
        paths.push(entry.path);
    }
    let outside = [&terms.text, &terms.notice].into_iter().flatten().filter(|e| terms.at != folder && e.mode.starts_with("100") && e.size <= TEXT);
    for entry in outside {
        wanted.push(Wanted { path: entry.path.clone(), sha: entry.sha.clone(), size: Some(entry.size), spare: true });
        paths.push(above(entry));
    }
    let got = errand.files(repo, commit, &wanted).await?;
    let mut files: Vec<_> = paths.into_iter().zip(got).filter_map(|(path, bytes)| Some(File { path, bytes: bytes?.into() })).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// The license of what was loaded: by the text with its terms, else by what its maker says.
fn licensed(files: &[File], terms: &Terms, folder: &str, hub: Option<&str>, entry: Option<&Value>) -> License {
    let path = terms.text.as_ref().map(|text| if terms.at == folder { last(&text.path).to_string() } else { above(text) });
    let text = path.as_ref().map(|path| (path.as_str(), files.iter().find(|f| f.path == *path).and_then(File::text)));
    license::license(text, hub, says(files, entry).as_deref())
}

/// The license that the maker names at the top of the skill, on the card of the plugin, or in a list.
fn says(files: &[File], entry: Option<&Value>) -> Option<String> {
    let card = |value: &Value| value["license"].as_str().map(String::from);
    let of = |file: &File| match sign(&file.path)? {
        Sign::Skill("") => Paper::read(file.text()?).more.iter().find_map(|line| line.strip_prefix("license:")).map(|l| l.trim().to_string()),
        Sign::Plugin("") => card(&serde_json::from_slice(&file.bytes).ok()?),
        _ => None,
    };
    files.iter().find_map(of).or_else(|| entry.and_then(card))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, text: &str) -> File {
        File { path: path.into(), bytes: text.as_bytes().into() }
    }

    #[test]
    fn the_root_is_called_like_its_repository() {
        assert_eq!([called("a/tools", ""), called("a/tools", "skills/x"), called("a/tools", "x")], ["tools", "x", "x"]);
        // Unless it says itself what it is called.
        let (card, skill) = ([file(".claude-plugin/plugin.json", "{\"name\": \"desk-kit\"}"), file("skills/a/SKILL.md", "---\nname: a\n---\nText")], [file("SKILL.md", "---\nname: minutes-and-tasks\n---\nText")]);
        assert_eq!([itself(&card, What::Plugin, ""), itself(&card, What::Plugin, "kit"), itself(&skill, What::Skill, "")].map(Option::unwrap), ["desk-kit", "desk-kit", "minutes-and-tasks"]);
        assert_eq!([itself(&skill, What::Skill, "x"), itself(&card, What::Skill, ""), itself(&[file("plugin.json", "{\"name\": \"a\\nb\"}")], What::Plugin, ""), itself(&[file("SKILL.md", "Text")], What::Skill, "")], [const { None }; 4]);
    }

    #[test]
    fn the_maker_says_the_license_at_the_top_or_on_the_card() {
        let skill = file("SKILL.md", "---\nname: a\ndescription: b\nlicense: MIT\n---\nlicense: GPL-3.0\n");
        assert_eq!(says(&[file("more/SKILL.md", "---\nlicense: ISC\n---\n"), skill], None).as_deref(), Some("MIT"));
        assert_eq!(says(&[file(".claude-plugin/plugin.json", "{\"license\": \"Apache-2.0\"}")], None).as_deref(), Some("Apache-2.0"));
        assert_eq!(says(&[file(".claude-plugin/plugin.json", "{")], Some(&serde_json::json!({ "license": "ISC" }))).as_deref(), Some("ISC"));
        assert_eq!(says(&[file("a.md", "license: MIT")], None), None);
    }

    #[test]
    fn terms_from_above_have_one_of_two_names() {
        let named = |path: &str| above(&Entry { path: path.into(), ..Default::default() });
        assert_eq!([named("LICENSE"), named("skills/licence.md"), named("NOTICE.txt"), named("COPYING")], ["../LICENSE", "../LICENSE", "../NOTICE", "../LICENSE"]);
    }

    #[test]
    fn each_of_several_things_opens_by_itself() {
        let commit = "0".repeat(40);
        let kit = row("a/b", &commit, None, "kit".into(), What::Plugin, Via::List);
        let kit = Row { title: "The kit".into(), line: "Does it.".into(), want: Want { entry: Some(Value::Null), ..kit.want.clone() }, ..kit };
        let rows = [("", What::Skill, None), ("skills/x", What::Skill, None), ("kit", What::Plugin, Some(&kit))].map(|(folder, what, listed)| row("a/b", &commit, listed, folder.into(), what, Via::Pasted));
        assert_eq!(rows.each_ref().map(|r| (r.title.as_str(), r.line.as_str())), [("b", "a/b"), ("x", "skills/x"), ("The kit", "Does it.")]);
        assert_eq!(rows[1].want, Want { repo: "a/b".into(), path: Some("skills/x".into()), commit: Some(commit), what: Some(What::Skill), ..Default::default() });
        assert!(rows[2].want.entry.is_some());
    }

    #[test]
    fn a_marketplace_file_speaks_of_its_own_folders() {
        let entry = |path: &str| Entry { path: path.into(), ..Default::default() };
        let tree = Tree { commit: "0".repeat(40), entries: ["kit/skills/a/SKILL.md", "kit/skills/b/SKILL.md", "own/SKILL.md"].map(entry).into(), ..Default::default() };
        let text = serde_json::json!({ "plugins": [
            { "name": "all", "source": "./", "strict": false, "skills": ["./own"] },
            { "name": "kit", "source": "./kit", "description": "The first." }, { "name": "again", "source": "./kit" }, { "name": "none", "source": "./none" },
            { "name": "other", "source": { "source": "github", "repo": "c/d", "commit": "1".repeat(40), "path": "own" } }, { "name": "before", "source": { "source": "github", "repo": "a/b", "commit": "1".repeat(40), "path": "own" } },
        ] }).to_string();
        let all = listed(text.as_bytes(), "a/b", &tree);
        assert_eq!(all.iter().map(|(folder, row)| (folder.as_str(), row.name.as_str(), row.what)).collect::<Vec<_>>(), [("kit", "kit", What::Plugin)]);
        assert!(listed(b"<html>", "a/b", &tree).is_empty());
    }

    #[test]
    fn a_skill_is_known_by_its_name_in_any_letters() {
        assert!(alike("Meeting minutes", "meeting-minutes") && alike("会議メモ", "会議メモ"));
        // Nothing is no name, and other letters are another one.
        assert!(!alike("会議メモ", "翻訳メモ") && !alike("会議メモ", "") && !alike("", "") && !alike("会議 c", "報告 c"));
        let files = [file("more/SKILL.md", "---\nname: b\n---\n"), file("skill.md", "---\nname: Minutes of a meeting\n---\n")];
        assert_eq!(["minutes-of-a-meeting", "protocol", "b"].map(|skill| is_called(skill, "protocol", &files)), [true, true, false]);
    }

    #[test]
    fn terms_are_those_of_the_folder_or_from_above() {
        let entry = |path: &str| Some(Entry { path: path.into(), ..Default::default() });
        let (own, root) = (Terms { text: entry("x/LICENSE.txt"), at: "x".into(), ..Default::default() }, Terms { text: entry("LICENSE"), ..Default::default() });
        let files = [file("LICENSE.txt", "Ours alone."), file("../LICENSE", "Theirs.")];
        assert_eq!([licensed(&files, &own, "x", None, None), licensed(&files, &root, "x", None, None)], [License::Own("LICENSE.txt".into()), License::Own("../LICENSE".into())]);
        assert_eq!([licensed(&files, &root, "x", Some("EUPL-1.2"), None), licensed(&files[..1], &root, "x", Some("MIT"), None), licensed(&files, &Terms::default(), "x", None, None)], [License::Named("EUPL-1.2".into()), License::Unchecked, License::Missing]);
    }
}
