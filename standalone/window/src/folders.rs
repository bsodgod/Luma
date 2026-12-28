//! Whether a folder is there. One on another computer that is off answers only after some twenty seconds, and the window
//! must not stand still for that long. So it goes by the last answer, while a thread of its own looks again.

use crate::jobs::local;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a folder counts as there before the first answer.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long an answer holds.
const FRESH: Duration = Duration::from_secs(20);
/// How long the window waits for an answer when the person has just asked for the folder.
const MOMENT: Duration = Duration::from_secs(1);

static KNOWN: Mutex<BTreeMap<PathBuf, Known>> = Mutex::new(BTreeMap::new());
static ANSWERED: Condvar = Condvar::new();
static NEWS: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Is {
    There,
    Gone,
    /// Its drive is not there, or its computer does not answer.
    Away,
}

impl Is {
    pub fn why(self, path: &str) -> String {
        match self {
            Self::Away => format!("The drive or the computer with the folder {path} does not answer. Try again once it is there."),
            _ => format!("The folder {path} is gone."),
        }
    }
}

struct Known {
    last: Option<Is>,
    looking: bool,
    /// When it began to look, or had its answer.
    since: Instant,
}

impl Known {
    fn there(&self, now: Instant) -> bool {
        self.last.map_or(now.duration_since(self.since) < PATIENCE, |is| is == Is::There)
    }
}

fn known() -> MutexGuard<'static, BTreeMap<PathBuf, Known>> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

fn ask(path: &Path) -> Is {
    match path {
        path if path.is_dir() => Is::There,
        path if path.ancestors().last().is_some_and(Path::is_dir) => Is::Gone,
        _ => Is::Away,
    }
}

/// Looks again in the background, unless it does already or its answer is younger than this.
fn begin(all: &mut BTreeMap<PathBuf, Known>, path: &Path, fresh: Duration) {
    let now = Instant::now();
    let one = all.entry(path.into()).or_insert(Known { last: None, looking: false, since: now });
    if one.looking || one.last.is_some() && now.duration_since(one.since) < fresh {
        return;
    }
    (one.looking, one.since) = (true, now);
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let is = ask(&path);
        if let Some(one) = known().get_mut(&path) {
            let now = Instant::now();
            let was = one.there(now);
            (one.last, one.looking, one.since) = (Some(is), false, now);
            NEWS.fetch_or(was != one.there(now), Ordering::Relaxed);
        }
        ANSWERED.notify_all();
    });
}

/// Whether it is there, as far as that is known without waiting.
pub fn there(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    if local(path) {
        return path.is_dir();
    }
    let mut all = known();
    begin(&mut all, path, FRESH);
    all.get(path).is_some_and(|one| one.there(Instant::now()))
}

/// Whether a first answer is still to come.
pub fn unsure(path: impl AsRef<Path>) -> bool {
    there(&path) && known().get(path.as_ref()).is_some_and(|one| one.last.is_none())
}

/// Whether a newer answer is still to come, however long that takes. What begins by itself waits for it.
pub fn awaited(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    if local(path) {
        return false;
    }
    let mut all = known();
    begin(&mut all, path, FRESH);
    all.get(path).is_some_and(|one| one.looking)
}

/// What is known of it by now, without waiting. It looks again if that is old.
pub fn last(path: impl AsRef<Path>) -> Option<Is> {
    let path = path.as_ref();
    if local(path) {
        return Some(ask(path));
    }
    let mut all = known();
    begin(&mut all, path, FRESH);
    all.get(path)?.last
}

/// Looks now, because the person wants to go there. What does not answer within a moment is away.
pub fn look(path: impl AsRef<Path>) -> Is {
    let path = path.as_ref();
    if local(path) {
        return ask(path);
    }
    let mut all = known();
    begin(&mut all, path, Duration::ZERO);
    let waiting = |all: &mut BTreeMap<PathBuf, Known>| all.get(path).is_some_and(|one| one.looking);
    let all = ANSWERED.wait_timeout_while(all, MOMENT, waiting).unwrap_or_else(|e| e.into_inner()).0;
    all.get(path).filter(|one| !one.looking).and_then(|one| one.last).unwrap_or(Is::Away)
}

/// Where a path is now, if it was in the folder that has another place or name.
pub fn moved(path: &str, from: &str, to: &str) -> Option<String> {
    let rest = path.strip_prefix(from).filter(|rest| rest.is_empty() || rest.starts_with(['\\', '/']))?;
    Some(format!("{to}{rest}"))
}

/// Whether a folder came or went since this was asked last.
pub fn news() -> bool {
    NEWS.swap(false, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_in_a_folder_moves_with_it() {
        let to = |path| moved(path, "D:\\work", "E:\\new");
        assert_eq!([to("D:\\work"), to("D:\\work\\a\\b"), to("D:/work"), to("D:\\works")], [Some("E:\\new".into()), Some("E:\\new\\a\\b".into()), None, None]);
    }

    #[test]
    fn a_folder_counts_as_there_until_it_is_known_better() {
        let now = Instant::now();
        let one = |last, since: u64| Known { last, looking: true, since: now - Duration::from_secs(since) }.there(now);
        assert_eq!([one(None, 0), one(None, 4)], [true, false]);
        // An answer stands however long the next look takes.
        assert_eq!([one(Some(Is::There), 40), one(Some(Is::Gone), 0), one(Some(Is::Away), 0)], [true, false, false]);
    }

    #[test]
    fn a_missing_folder_is_told_from_a_missing_drive() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!([look(here), look(here.join("not there"))], [Is::There, Is::Gone]);
        if let Some(free) = ('D'..='Z').map(|c| PathBuf::from(format!("{c}:\\"))).find(|drive| !drive.exists()) {
            assert!(awaited(free.join("work")) && !awaited(here));
            assert_eq!(look(free.join("work")), Is::Away);
            assert!(!awaited(free.join("work")));
            // The answer is kept, and nobody has to wait for it.
            assert!(!there(free.join("work")));
        }
    }
}
