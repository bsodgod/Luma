//! What Luma itself offers under Find, and its lists. All words in `picks.json` are ours; no text of others ships.

use super::{List, Maker, Pick, Row, Source, Via, Want, What, known};
use serde::Deserialize;
use std::sync::LazyLock;

const FILE: &str = include_str!("picks.json");
const LISTS: [&str; 3] = ["community", "work", "official"];

#[derive(Default, Deserialize)]
#[serde(default)]
struct Listed {
    id: String,
    repo: String,
    commit: String,
    path: String,
    sha: String,
    about: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Read {
    skills: Vec<Pick>,
    plugins: Vec<Pick>,
    lists: Vec<Listed>,
}

struct All {
    skills: Vec<Pick>,
    plugins: Vec<Pick>,
    lists: Vec<List>,
}

/// The tests, and a window that asks the made-up store, need picks that lie there.
fn file() -> &'static str {
    #[cfg(any(test, feature = "driver"))]
    if cfg!(test) || super::test_store().is_some() {
        return include_str!("picks.sample.json");
    }
    FILE
}

static ALL: LazyLock<All> = LazyLock::new(|| of(file()));

fn of(file: &str) -> All {
    let read: Read = serde_json::from_str(file).unwrap_or_default();
    let list = |l: Listed| Some(List { id: LISTS.into_iter().find(|id| *id == l.id)?, repo: l.repo, commit: l.commit, path: l.path, sha: l.sha, about: l.about });
    let lists: Vec<_> = read.lists.into_iter().filter_map(list).collect();
    let plugins = read.plugins.into_iter().filter_map(|p| {
        let list = lists.iter().find(|l| l.id == p.list)?;
        Some(Pick { repo: list.repo.clone(), commit: list.commit.clone(), ..p })
    });
    All { skills: read.skills, plugins: plugins.collect(), lists }
}

/// The first page, in the order of the file.
pub fn rows(what: What) -> Vec<Row> {
    let row = |p: &Pick| {
        let want = Want { repo: p.repo.clone(), path: Some(p.path.clone()), skill: None, commit: Some(p.commit.clone()), what: Some(what), via: Via::Pick, entry: None, title: p.title.clone() };
        let maker = if p.maker == "known" { known::maker(&p.repo) } else { Maker::Community };
        Row { title: p.title.clone(), line: p.about.clone(), name: p.path.rsplit('/').next().unwrap_or_default().into(), group: p.group.clone(), what, want, maker }
    };
    if what == What::Skill { &ALL.skills } else { &ALL.plugins }.iter().map(row).collect()
}

/// The pick that lies there.
pub fn pick(from: &Source) -> Option<&'static Pick> {
    ALL.skills.iter().chain(&ALL.plugins).find(|p| p.repo == from.repo && p.path == from.path)
}

pub fn lists() -> &'static [List] {
    &ALL.lists
}

#[cfg(test)]
mod tests {
    use super::{FILE, What, known, lists, of, rows};
    use crate::market::{Maker, names};
    use serde_json::Value;
    use std::collections::HashSet;

    /// Each repository at the one version that somebody read.
    const PINNED: [(&str, &str); 5] = [
        ("anthropics/skills", "719bc4d770751e89b8937629f83a2f87bcdef070"),
        ("anthropics/knowledge-work-plugins", "cda82fc853026cda5cfac488ea6d931cf5c89859"),
        ("anthropics/claude-plugins-official", "c9308d8f85c0dd11919e9c9620743e5246980241"),
        ("github/awesome-copilot", "72b50b3a8e3730d0d4f715cb8202740894414f74"),
        ("HexRaysSA/claude-marketplace", "82d6625b103775d3e861ff506a5339397841b1e8"),
    ];

    #[test]
    fn a_build_for_tests_has_the_samples() {
        assert_eq!(lists().iter().map(|l| l.id).collect::<Vec<_>>(), ["community", "work", "official"]);
        for row in rows(What::Skill).into_iter().chain(rows(What::Plugin)) {
            assert!(row.title.chars().count() <= 22 && row.want.commit.is_some_and(|c| c.len() == 40) && row.want.repo.starts_with("sample-"), "{}", row.title);
        }
    }

    #[test]
    fn the_real_picks_are_whole() {
        let (all, raw) = (of(FILE), serde_json::from_str::<Value>(FILE).unwrap());
        assert_eq!((all.skills.len(), all.plugins.len(), all.lists.len()), (23, 9, 3));
        // A field whose name is written wrong would be empty without a word.
        for pick in raw["skills"].as_array().unwrap() {
            assert_eq!(pick.as_object().unwrap().keys().collect::<HashSet<_>>(), ["group", "title", "about", "repo", "path", "commit", "license", "maker", "try", "words", "needs", "files"].map(String::from).iter().collect(), "{}", pick["title"]);
        }
        for pick in raw["plugins"].as_array().unwrap() {
            assert_eq!(pick.as_object().unwrap().keys().collect::<HashSet<_>>(), ["group", "title", "about", "list", "path", "license", "maker", "try"].map(String::from).iter().collect(), "{}", pick["title"]);
        }
        let hash = |sum: &str| sum.len() == 40 && sum.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
        for pick in all.skills.iter().chain(&all.plugins) {
            let title = &pick.title;
            assert!(PINNED.contains(&(&pick.repo, &pick.commit)), "{title}");
            assert!((1..=22).contains(&title.chars().count()) && !pick.group.is_empty() && pick.about.ends_with('.') && pick.about.chars().count() <= 80, "{title}");
            assert!(pick.needs.is_empty() || pick.needs.ends_with('.'), "{title}");
            assert!(!pick.path.is_empty() && !pick.path.contains('\\') && !pick.path.starts_with('/') && !pick.path.ends_with('/'), "{title}");
            assert_eq!(pick.maker, if known::maker(&pick.repo) == Maker::Known { "known" } else { "community" }, "{title}");
            assert_ne!(known::maker(&pick.repo), Maker::Unknown, "{title}");
            assert!(pick.files.is_empty() || pick.files.iter().any(|f| names::is(&f.0, "SKILL.md")) && pick.files.iter().all(|f| hash(&f.1)), "{title}");
        }
        for pick in &all.skills {
            let small = |word: &String| *word == word.to_lowercase() && !word.is_empty();
            assert!((5..=12).contains(&pick.words.len()) && pick.words.iter().all(small), "{}", pick.title);
        }
        let all_different = |of: Vec<&str>| of.iter().collect::<HashSet<_>>().len() == of.len();
        assert!(all_different(all.skills.iter().map(|p| p.title.as_str()).collect()) && all_different(all.plugins.iter().map(|p| p.title.as_str()).collect()));
        assert!(all_different(all.skills.iter().map(|p| p.path.as_str()).collect()));
        // Each group stands in one piece.
        let mut groups: Vec<_> = all.skills.iter().map(|p| p.group.as_str()).collect();
        groups.dedup();
        assert!(all_different(groups));
        for list in &all.lists {
            assert!(PINNED.contains(&(&list.repo, &list.commit)) && list.about.ends_with('.') && !list.path.is_empty() && (list.sha.is_empty() || hash(&list.sha)), "{}", list.id);
        }
    }
}
