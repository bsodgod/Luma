//! Which of the person's own skills Luma has seen, in `skills-seen.json`. A program or a model can lay one among them, and
//! OMP then gives it to every chat, so what Luma did not write itself says so until the person knows it.

use super::list::{From, Skill};
use crate::hub;
use crate::keep::Kept;
use crate::market::now;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

const NAME: &str = "skills-seen";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    /// When it began, in seconds since 1970. All that was there by then counts as known.
    since: u64,
    /// By the path of its SKILL.md, for two of them can have one name.
    known: BTreeMap<String, Known>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    at: u64,
    ok: bool,
}

/// What was kept. If that is lost all of them are new, or one that was laid there meanwhile would pass for known.
pub fn load() -> Kept<Seen> {
    let mut seen = Kept::<Seen>::load(NAME);
    if seen.aside.is_some() || seen.now.since == 0 && !fresh(&std::fs::read(hub::home().join(format!("{NAME}.json")))) {
        seen.now = Seen { since: now(), ..Default::default() };
        // If this does not work, it is said when the list was read and is saved with it.
        let _ = seen.save();
    }
    seen
}

/// Whether nothing was ever kept: there is no file, or the empty one that `market` makes.
fn fresh(file: &io::Result<Vec<u8>>) -> bool {
    match file {
        Ok(text) => text.trim_ascii() == b"{}",
        Err(e) => e.kind() == ErrorKind::NotFound,
    }
}

/// Windows writes one path in many ways.
fn key(file: &Path) -> String {
    file.components().collect::<PathBuf>().to_string_lossy().to_lowercase()
}

impl Seen {
    /// Takes in what there is now, and says whether anything changed.
    pub fn look(&mut self, all: &[Skill], now: u64) -> bool {
        let there: Vec<_> = all.iter().filter(|s| matches!(s.from, From::Own | From::Shared | From::Learned)).map(|s| key(&s.file)).collect();
        let (first, before) = (self.since == 0, self.clone());
        if first {
            self.since = now.max(1);
        }
        let names: HashSet<_> = there.iter().collect();
        self.known.retain(|file, _| names.contains(file));
        for file in there {
            self.known.entry(file).or_insert(Known { at: now, ok: first });
        }
        *self != before
    }

    /// The person knows it, or Luma wrote it.
    pub fn know(&mut self, file: &Path, now: u64) {
        self.known.entry(key(file)).or_insert(Known { at: now, ok: true }).ok = true;
    }

    /// Since when it is there, if nobody knows it.
    pub fn new_since(&self, file: &Path) -> Option<u64> {
        self.known.get(&key(file)).filter(|known| !known.ok).map(|known| known.at)
    }
}

#[cfg(test)]
mod tests {
    use super::{ErrorKind, Seen, fresh, io};
    use crate::skills::list::{From, Skill, When};
    use std::path::Path;

    fn skill(name: &str, from: From) -> Skill {
        Skill { name: name.into(), line: String::new(), file: format!("D:\\skills\\{name}\\SKILL.md").into(), from, usual: When::Fits, least: When::Fits, size: (0, 0), problem: String::new() }
    }

    fn new(seen: &Seen, name: &str) -> Option<u64> {
        seen.new_since(Path::new(&format!("D:\\skills\\{name}\\SKILL.md")))
    }

    #[test]
    fn what_comes_later_is_new() {
        // The floor writes `{}`.
        let mut seen: Seen = serde_json::from_str("{}").unwrap();
        let mut all = vec![skill("a", From::Own), skill("b", From::Shared)];
        assert!(seen.look(&all, 100) && !seen.look(&all, 200));
        assert_eq!([new(&seen, "a"), new(&seen, "b")], [None, None]);
        all.extend([skill("c", From::Learned), skill("d", From::Plugin), skill("e", From::Here)]);
        assert!(seen.look(&all, 300) && !seen.look(&all, 400));
        // Plugins and what lies in the open folder are not the person's own.
        assert_eq!([new(&seen, "c"), new(&seen, "d"), new(&seen, "e")], [Some(300), None, None]);
        assert_eq!(serde_json::from_slice::<Seen>(&serde_json::to_vec(&seen).unwrap()).unwrap(), seen);
        seen.know(Path::new("d:/skills/C/SKILL.md"), 500);
        assert_eq!(new(&seen, "c"), None);
        // One that went and came back is another one.
        assert!(seen.look(&all[1..], 600) && seen.look(&all, 700));
        assert_eq!([new(&seen, "a"), new(&seen, "c")], [Some(700), None]);
    }

    #[test]
    fn what_luma_writes_is_known_before_the_list_is_read() {
        let mut seen = Seen::default();
        seen.look(&[], 100);
        seen.know(Path::new("D:\\skills\\mine\\SKILL.md"), 200);
        seen.look(&[skill("mine", From::Own), skill("other", From::Own)], 300);
        assert_eq!([new(&seen, "mine"), new(&seen, "other")], [None, Some(300)]);
    }

    #[test]
    fn what_is_lost_is_not_known() {
        // It begins only where nothing ever was. A file that is held, or that says something else, had something in it.
        assert!(fresh(&Err(ErrorKind::NotFound.into())) && fresh(&Ok(b"{}\r\n".to_vec())));
        assert!(!fresh(&Err(ErrorKind::PermissionDenied.into())) && !fresh(&Err(io::Error::from_raw_os_error(32))));
        assert!(!fresh(&Ok(b"{\"since\": \"x\"}".to_vec())) && !fresh(&Ok(vec![])));
        let mut seen = Seen { since: 50, ..Default::default() };
        seen.look(&[skill("a", From::Own)], 100);
        assert_eq!(new(&seen, "a"), Some(100));
    }
}
