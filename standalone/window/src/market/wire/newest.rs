//! Looking whether there is a newer version of what was added. A newer commit alone says nothing, because most of them change
//! something else in the repository, so the files themselves are compared by their sums.

use super::open::ABOVE;
use super::{Errand, git_sum};
use crate::market::{Entry, File, Newest, Pack, Pick, Trouble, Via, Want, What, picks, shelf};
use std::collections::BTreeMap;

/// So many repositories are looked at in one go. Each can take two of the sixty requests that GitHub allows in an hour.
const MOST: usize = 20;

/// One repository after the other. One that could not be looked at is missing in the answer.
pub async fn newest(mut errand: Errand, packs: Vec<Pack>) -> Result<Vec<(String, Newest)>, Trouble> {
    let (mut said, mut why) = (vec![], None);
    for pack in in_turn(packs) {
        match look(&mut errand, &pack).await {
            Ok(newest) => said.push((pack.id, newest)),
            Err(trouble) => {
                // Whatever comes after it would end the same way.
                let last = matches!(trouble, Trouble::NoNode | Trouble::Offline(_) | Trouble::Busy(..) | Trouble::Ended);
                why.get_or_insert(trouble);
                if last {
                    break;
                }
            }
        }
    }
    match why {
        Some(why) if said.is_empty() => Err(why),
        _ => Ok(said),
    }
}

/// The things of the first repositories, those of one behind each other. What is from this PC has none. Those that Luma's
/// own lists name need little or nothing from GitHub, so they go first, before a pause or no connection ends it.
fn in_turn(packs: Vec<Pack>) -> Vec<Pack> {
    let mut repos: Vec<(String, Vec<Pack>)> = vec![];
    for pack in packs.into_iter().filter(|p| p.via != Via::Pc && !p.from.repo.is_empty()) {
        let repo = pack.from.repo.to_lowercase();
        match repos.iter().position(|(name, _)| *name == repo) {
            Some(at) => repos[at].1.push(pack),
            None if repos.len() < MOST => repos.push((repo, vec![pack])),
            None => {}
        }
    }
    let mut all: Vec<_> = repos.into_iter().flat_map(|(_, all)| all).collect();
    all.sort_by_key(|pack| match pack.via {
        Via::Pick => 0,
        Via::List => 1,
        _ => 2,
    });
    all
}

async fn look(errand: &mut Errand, pack: &Pack) -> Result<Newest, Trouble> {
    if let Some(pick) = picks::pick(&pack.from).filter(|_| pack.via == Via::Pick) {
        return fixed(errand, pack, &pick.commit, Some(pick), None).await;
    }
    if pack.via == Via::List && let Some(want) = listed(errand, pack).await? {
        return fixed(errand, pack, &want.commit.clone().unwrap_or_default(), None, Some(want)).await;
    }
    let (repo, gone) = (&pack.from.repo, || Newest { commit: pack.commit.clone(), gone: true, want: None });
    let tree = match errand.tree(repo, "HEAD").await {
        Err(Trouble::Gone) => return Ok(gone()),
        tree => whole(tree?)?,
    };
    let now = tree.inside(&pack.from.path);
    if now.is_empty() {
        return Ok(gone());
    }
    let same = same(errand, pack, now).await?;
    if same && !tree.moved {
        return Ok(kept(pack));
    }
    let about = match errand.about(repo).await {
        Err(Trouble::Gone) => return Ok(gone()),
        about => about?,
    };
    Ok(judged(pack, same, &tree.commit, about.number, &about.full))
}

fn kept(pack: &Pack) -> Newest {
    Newest { commit: pack.commit.clone(), ..Default::default() }
}

/// What it means that the repository has this number and this name now.
fn judged(pack: &Pack, same: bool, commit: &str, number: u64, full: &str) -> Newest {
    // Without a number nobody can tell whether the address still belongs to the same maker, so nothing of it is offered.
    if pack.repo_id == 0 {
        return kept(pack);
    }
    if pack.repo_id != number {
        return Newest { gone: true, ..kept(pack) };
    }
    let commit = if same { &pack.commit } else { commit }.to_string();
    let renamed = !full.eq_ignore_ascii_case(&pack.from.repo);
    let want = renamed.then(|| Want { repo: full.into(), path: Some(pack.from.path.clone()), skill: None, commit: Some(commit.clone()), what: Some(pack.what), via: pack.via, entry: None, title: pack.title.clone() });
    Newest { commit, gone: false, want }
}

/// Compares it with the version that Luma itself or one of its lists names now.
async fn fixed(errand: &mut Errand, pack: &Pack, commit: &str, pick: Option<&Pick>, want: Option<Want>) -> Result<Newest, Trouble> {
    if commit == pack.commit {
        return Ok(kept(pack));
    }
    let now = match pick.filter(|p| !p.files.is_empty()) {
        Some(pick) => pick.files.iter().map(|(path, sha, size)| Entry { path: path.clone(), mode: String::new(), sha: sha.clone(), size: *size }).collect(),
        None => whole(errand.tree(&pack.from.repo, commit).await?)?.inside(&pack.from.path),
    };
    if now.is_empty() {
        return Err(Trouble::Gone);
    }
    if same(errand, pack, now).await? { Ok(kept(pack)) } else { Ok(Newest { commit: commit.into(), gone: false, want }) }
}

fn whole(tree: super::Tree) -> Result<super::Tree, Trouble> {
    if tree.cut { Err(Trouble::TooLarge(String::new())) } else { Ok(tree) }
}

/// Its entry in one of the lists that this Luma has.
async fn listed(errand: &mut Errand, pack: &Pack) -> Result<Option<Want>, Trouble> {
    for id in if pack.what == What::Skill { ["community"].as_slice() } else { &["work", "official"] } {
        let rows = shelf::list_of(errand, id).await?;
        if let Some(row) = rows.all.into_iter().find(|row| row.want.repo.eq_ignore_ascii_case(&pack.from.repo) && row.want.path.as_ref() == Some(&pack.from.path)) {
            return Ok(Some(row.want));
        }
    }
    Ok(None)
}

/// Whether the kept original has the same files.
async fn same(errand: &mut Errand, pack: &Pack, now: Vec<Entry>) -> Result<bool, Trouble> {
    let id = pack.id.clone();
    let (load, _) = errand.with(move |luma, cx| luma.market_original(&id, false, cx))?.await.map_err(Trouble::Other)?;
    Ok(errand.behind(move || equal(&load.files, &now)).await)
}

/// The same paths with the same sums. The terms from above its folder are not its own.
fn equal(kept: &[File], now: &[Entry]) -> bool {
    let kept: BTreeMap<_, _> = kept.iter().filter(|f| !ABOVE.contains(&f.path.as_str())).map(|f| (f.path.as_str(), git_sum(&f.bytes))).collect();
    let now: BTreeMap<_, _> = now.iter().filter(|e| !ABOVE.contains(&e.path.as_str())).map(|e| (e.path.as_str(), e.sha.clone())).collect();
    kept == now
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::Source;

    fn pack(repo: &str, via: Via) -> Pack {
        Pack { id: repo.into(), from: Source { repo: repo.into(), path: "skills/x".into() }, via, commit: "old".into(), repo_id: 7, title: "X".into(), ..Default::default() }
    }

    #[test]
    fn versions_are_compared_by_their_files() {
        let file = |path: &str, text: &str| File { path: path.into(), bytes: text.as_bytes().into() };
        let entry = |path: &str, text: &str| Entry { path: path.into(), mode: "100644".into(), sha: git_sum(text.as_bytes()), size: 0 };
        let kept = [file("../LICENSE", "MIT"), file("SKILL.md", "one"), file("a/b.md", "two")];
        assert!(equal(&kept, &[entry("a/b.md", "two"), entry("SKILL.md", "one")]));
        assert!(equal(&kept, &[entry("SKILL.md", "one"), entry("a/b.md", "two"), entry("../LICENSE", "other")]));
        // Changed, one more, one less, and one with another name.
        assert!(!equal(&kept, &[entry("SKILL.md", "One"), entry("a/b.md", "two")]));
        assert!(!equal(&kept, &[entry("SKILL.md", "one"), entry("a/b.md", "two"), entry("c.md", "")]));
        assert!(!equal(&kept, &[entry("SKILL.md", "one")]));
        assert!(!equal(&kept, &[entry("SKILL.md", "one"), entry("a/B.md", "two")]));
    }

    #[test]
    fn a_repository_can_change_its_name_and_its_owner() {
        let of = |id: u64, same: bool, number: u64, full: &str| judged(&Pack { repo_id: id, ..pack("a/b", Via::Search) }, same, "new", number, full);
        assert_eq!(of(7, false, 7, "A/b"), Newest { commit: "new".into(), gone: false, want: None });
        assert_eq!(of(7, false, 8, "a/b"), Newest { commit: "old".into(), gone: true, want: None });
        // Nobody knows whose it was, so nothing is offered.
        assert_eq!(of(0, false, 8, "a/b"), Newest { commit: "old".into(), gone: false, want: None });
        let renamed = of(7, false, 7, "c/d");
        assert_eq!((renamed.commit.as_str(), renamed.want.as_ref().map(|w| (w.repo.as_str(), w.path.as_deref(), w.commit.as_deref(), w.via))), ("new", Some(("c/d", Some("skills/x"), Some("new"), Via::Search))));
        let moved = of(7, true, 7, "c/d");
        assert_eq!((moved.commit.as_str(), moved.want.and_then(|w| w.commit).as_deref()), ("old", Some("old")));
    }

    #[test]
    fn things_of_one_repository_stand_together() {
        let mut packs = vec![pack("a/one", Via::Search), pack("a/two", Via::Pasted), pack("A/One", Via::Pick), pack("", Via::Pc)];
        packs.extend((0..30).map(|i| pack(&format!("b/{i}"), Via::Search)));
        packs.extend([pack("a/two", Via::Search), pack("b/3", Via::List)]);
        let all: Vec<_> = in_turn(packs).into_iter().map(|p| p.id).collect();
        assert_eq!(all[..6], ["A/One", "b/3", "a/one", "a/two", "a/two", "b/0"]);
        assert_eq!((all.len(), all.last().map(String::as_str)), (23, Some("b/17")));
    }
}
