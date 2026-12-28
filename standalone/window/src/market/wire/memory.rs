//! What GitHub said of repositories, for as long as it can be believed. Luma runs for weeks, and meanwhile a maker takes a
//! version back, or an address gets another owner.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// So long a branch is not asked again for its newest version.
const HEAD: Duration = Duration::from_secs(60);
/// So long the rest holds: enough to look through the things of one repository.
const REST: Duration = Duration::from_secs(600);

/// What GitHub says of a repository.
#[derive(Clone, Debug, PartialEq)]
pub struct About {
    /// It stays the same when the repository gets another name, and another repository of the old name has another one.
    pub number: u64,
    /// The name it has now.
    pub full: String,
    pub born: u64,
    pub license: Option<String>,
}

/// All of it by the name of the repository, in small letters.
#[derive(Default)]
pub struct Memory {
    heads: HashMap<(String, String), (String, Instant)>,
    about: HashMap<String, (About, Instant)>,
    own: HashMap<(String, String), (bool, Instant)>,
}

fn held<T: Clone>(kept: Option<&(T, Instant)>, most: Duration, now: Instant) -> Option<T> {
    kept.filter(|(_, when)| now.duration_since(*when) < most).map(|(what, _)| what.clone())
}

impl Memory {
    /// The commit that a branch or HEAD stands for.
    pub fn head(&self, repo: &str, branch: &str, now: Instant) -> Option<String> {
        held(self.heads.get(&(repo.to_lowercase(), branch.into())), HEAD, now)
    }

    /// Another commit can be one of another owner, so nothing that was said before it counts any more.
    pub fn heads(&mut self, repo: &str, branch: &str, commit: &str, now: Instant) {
        let repo = repo.to_lowercase();
        let before = self.heads.insert((repo.clone(), branch.into()), (commit.into(), now));
        if before.is_none_or(|(before, _)| before != commit) {
            self.about.remove(&repo);
            self.own.retain(|(of, _), _| *of != repo);
        }
        if branch == "HEAD" {
            self.own.insert((repo, commit.into()), (true, now));
        }
    }

    pub fn about(&self, repo: &str, now: Instant) -> Option<About> {
        held(self.about.get(&repo.to_lowercase()), REST, now)
    }

    pub fn tells(&mut self, repo: &str, about: About, now: Instant) {
        self.about.insert(repo.to_lowercase(), (about, now));
    }

    /// Whether this commit is the one that the maker gives out now.
    pub fn own(&self, repo: &str, commit: &str, now: Instant) -> Option<bool> {
        held(self.own.get(&(repo.to_lowercase(), commit.into())), REST, now)
    }

    pub fn owns(&mut self, repo: &str, commit: &str, own: bool, now: Instant) {
        self.own.insert((repo.to_lowercase(), commit.into()), (own, now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(number: u64) -> About {
        About { number, full: "a/b".into(), born: 1, license: None }
    }

    #[test]
    fn what_was_said_does_not_hold_for_ever() {
        let (mut memory, now) = (Memory::default(), Instant::now());
        let after = |seconds: u64| now + Duration::from_secs(seconds);
        memory.heads("A/b", "HEAD", "one", now);
        memory.tells("a/B", about(7), now);
        memory.owns("a/b", "old", false, now);
        assert_eq!((memory.head("a/b", "HEAD", after(59)).as_deref(), memory.head("a/b", "HEAD", after(60)), memory.head("a/b", "main", now)), (Some("one"), None, None));
        assert_eq!((memory.about("a/b", after(599)), memory.about("a/b", after(600))), (Some(about(7)), None));
        assert_eq!([memory.own("a/b", "one", after(599)), memory.own("a/b", "old", now), memory.own("a/b", "one", after(600)), memory.own("a/b", "two", now)], [Some(true), Some(false), None, None]);
    }

    #[test]
    fn a_new_version_may_be_that_of_a_new_owner() {
        let (mut memory, now) = (Memory::default(), Instant::now());
        memory.heads("a/b", "HEAD", "one", now);
        memory.tells("a/b", about(7), now);
        memory.tells("c/d", about(9), now);
        // The same one again changes nothing.
        memory.heads("a/b", "HEAD", "one", now);
        assert_eq!(memory.about("a/b", now), Some(about(7)));
        memory.heads("a/b", "HEAD", "two", now);
        assert_eq!((memory.about("a/b", now), memory.about("c/d", now)), (None, Some(about(9))));
        assert_eq!((memory.own("a/b", "one", now), memory.own("a/b", "two", now)), (None, Some(true)));
        // Whoever was asked about first, by an address with a version in it.
        let mut memory = Memory::default();
        memory.tells("a/b", about(7), now);
        memory.heads("a/b", "HEAD", "two", now);
        assert_eq!(memory.about("a/b", now), None);
    }
}
