//! A file of its own for what a feature remembers between runs: `<name>.json` beside `window.json`.

use crate::hub;
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The files that could not be read, and where a damaged one lies now, until the window has told the person. Some features
/// load theirs again later, on any thread.
static UNREAD: Mutex<Option<BTreeMap<PathBuf, Option<PathBuf>>>> = Mutex::new(Some(BTreeMap::new()));

/// What the person knows such a file as. That of permissions is not here: its page says it.
const NAMES: [(&str, &str); 27] = [
    ("ahead", "the plans in your chats"),
    ("artex", "your sign-in to Artex"),
    ("changed", "the notes about changed files"),
    ("check", "your checks"),
    ("chief", "your chiefs"),
    ("code", "the model you ask about code"),
    ("computer", "your settings for computer use"),
    ("cyber", "your cyber access"),
    ("done", "what counts as done"),
    ("doors", "your open doors"),
    ("goto", "the programs you had open in IDA"),
    ("instruct", "your instructions for models"),
    ("jobs", "your jobs"),
    ("market", "what you added from the market"),
    ("plan", "your plans"),
    ("quick", "your settings for the small box"),
    ("ran", "the commands of Try it"),
    ("recipes", "your recipes"),
    ("resume", "what you had not sent"),
    ("resume-pictures", "the pictures you had not sent"),
    ("skills", "your settings for skills"),
    ("swarm", "your settings for swarms"),
    ("swarmwatch", "your settings for watching swarms"),
    ("update", "your choice about newer versions"),
    ("usage", "your settings for usage"),
    ("versus", "your comparisons side by side"),
    ("work", "the list of work"),
];

/// What the pages of these say themselves if it is damaged.
const ON_PAGE: [&str; 2] = ["market", "recipes"];

/// What the person is told about one of them.
fn said(file: &Path, aside: Option<&Path>) -> Option<String> {
    let id = file.file_stem()?.to_str()?;
    let name = NAMES.iter().find(|n| n.0 == id)?.1;
    Some(match aside {
        Some(_) if ON_PAGE.contains(&id) => return None,
        Some(place) => format!("The file with {name} is damaged. It is kept as {}.", place.file_name()?.to_string_lossy()),
        None => format!("Another program is using the file with {name}, so {}. Quit Luma and start it again.", if id == "jobs" { "none will run" } else { "Luma goes on without it" }),
    })
}

/// What could not be read when Luma started, a line for each. Only the first call hears it.
pub fn unread() -> Vec<String> {
    let all = UNREAD.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    all.iter().filter_map(|(file, aside)| said(file, aside.as_deref())).collect()
}

/// Where a damaged file is kept. An older one that lies there stays.
pub fn aside(file: &Path, text: &[u8]) -> PathBuf {
    let free = |place: &PathBuf| !place.exists() || std::fs::read(place).is_ok_and(|old| old == text);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut places = std::iter::once("broken.json".to_string()).chain((now..now + 100).map(|n| format!("broken-{n}.json"))).map(|end| file.with_extension(end));
    places.find(free).unwrap_or_else(|| file.with_extension("broken.json"))
}

pub struct Kept<T> {
    file: PathBuf,
    /// It is there, but could not be read. It stays as it is.
    locked: bool,
    /// Where the file lies now that made no sense when Luma started.
    pub aside: Option<PathBuf>,
    pub now: T,
}

impl<T: Default + Serialize + DeserializeOwned> Kept<T> {
    pub fn load(name: &str) -> Self {
        Self::from(hub::home().join(format!("{name}.json")))
    }

    /// A file that makes no sense is set aside, not written over.
    pub fn from(file: PathBuf) -> Self {
        let kept = Self::read(file);
        if (kept.locked || kept.aside.is_some())
            && let Some(all) = UNREAD.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
        {
            all.insert(kept.file.clone(), kept.aside.clone());
        }
        kept
    }

    fn read(file: PathBuf) -> Self {
        for wait in [0, 100, 300] {
            // Another program, such as a virus scanner, may hold it for a moment.
            std::thread::sleep(Duration::from_millis(wait));
            match std::fs::read(&file) {
                Ok(text) => {
                    if let Ok(now) = serde_json::from_slice(&text) {
                        return Self { file, locked: false, aside: None, now };
                    }
                    let place = aside(&file, &text);
                    let moved = std::fs::rename(&file, &place).is_ok();
                    // One that stays where it is must not be written over.
                    return Self { file, locked: !moved, aside: moved.then_some(place), now: T::default() };
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self { file, locked: false, aside: None, now: T::default() },
                Err(_) => {}
            }
        }
        Self { file, locked: true, aside: None, now: T::default() }
    }

    /// Whether it still cannot be read. It is tried once more each time.
    pub fn stuck(&mut self) -> bool {
        if self.locked {
            *self = Self::read(self.file.clone());
        }
        self.locked
    }

    /// Whether the file says something else by now, or is gone. One that cannot be read for a moment says nothing.
    pub fn differs(&self) -> bool
    where
        T: PartialEq,
    {
        match std::fs::read(&self.file) {
            Ok(text) => serde_json::from_slice::<T>(&text).ok().is_none_or(|there| there != self.now),
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        }
    }

    /// It is there, but could not be read when Luma started. Nothing is written to it.
    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Goes on without what is in it, and keeps the file beside.
    pub fn put_aside(&mut self) {
        if let Ok(text) = std::fs::read(&self.file) {
            self.locked = std::fs::rename(&self.file, aside(&self.file, &text)).is_err();
        }
        self.now = T::default();
    }

    /// Writes it down as it is now. The error is made for the person to read.
    pub fn save(&self) -> Result<(), String> {
        if self.locked {
            // In the words of the start, so that both are one message.
            return Err(said(&self.file, None).unwrap_or_else(|| format!("{} could not be read when Luma started, so it is left alone. Quit Luma and start it again.", self.file.display())));
        }
        write(&self.file, &serde_json::to_vec_pretty(&self.now).map_err(|e| e.to_string())?).map_err(|e| format!("{} could not be saved: {e}", self.file.display()))
    }
}

/// Puts a whole file in the place of the old one, so that nobody ever sees half of it.
pub fn write(file: &Path, text: &[u8]) -> std::io::Result<()> {
    let mut part = file.as_os_str().to_owned();
    part.push(".part");
    let mut new = std::fs::File::create(&part)?;
    new.write_all(text)?;
    // Windows may write down the new name before what the file holds. After a power cut it would then be full of zeros.
    new.sync_all()?;
    drop(new);
    for wait in [50, 200] {
        if std::fs::rename(&part, file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(wait));
    }
    std::fs::rename(part, file)
}

#[cfg(test)]
mod tests {
    use super::{Kept, UNREAD, said};
    use std::os::windows::fs::OpenOptionsExt as _;

    #[test]
    fn it_comes_back_and_what_is_broken_is_set_aside() {
        let folder = std::env::temp_dir().join(format!("luma-keep-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("a.json");
        let mut kept = Kept::<Vec<u32>>::from(file.clone());
        kept.now = vec![1, 2];
        kept.save().unwrap();
        let again = Kept::<Vec<u32>>::from(file.clone());
        assert_eq!((again.now, again.aside), (vec![1, 2], None));
        std::fs::write(&file, "{").unwrap();
        let empty = Kept::<Vec<u32>>::from(file);
        assert!(empty.now.is_empty() && empty.aside.is_some_and(|aside| aside == folder.join("a.broken.json") && aside.exists()));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_second_damage_does_not_replace_the_first_copy() {
        let folder = std::env::temp_dir().join(format!("luma-keep-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("a.json");
        let copies: Vec<_> = ["{ 1", "{ 2"].iter().map(|text| {
            std::fs::write(&file, text).unwrap();
            let kept = Kept::<Vec<u32>>::from(file.clone());
            (std::fs::read_to_string(kept.aside.unwrap()).unwrap(), kept.locked)
        }).collect();
        assert_eq!(copies, [("{ 1".to_string(), false), ("{ 2".to_string(), false)]);
        assert_eq!(std::fs::read_to_string(folder.join("a.broken.json")).unwrap(), "{ 1");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_in_use_is_left_alone_and_told_once() {
        let folder = std::env::temp_dir().join(format!("luma-keep-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("jobs.json");
        std::fs::write(&file, "[1, 2]").unwrap();
        let held = std::fs::File::options().read(true).share_mode(0).open(&file).unwrap();
        let both = [Kept::<Vec<u32>>::from(file.clone()), Kept::from(file.clone())];
        drop(held);
        assert!(both.iter().all(|kept| kept.locked && kept.now.is_empty() && kept.save().is_err()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[1, 2]");
        // It can be read but not moved, so it is not written over either.
        std::fs::write(&file, "[1, 2").unwrap();
        let held = std::fs::File::options().read(true).share_mode(1).open(&file).unwrap();
        let stuck = Kept::<Vec<u32>>::from(file.clone());
        drop(held);
        assert!(stuck.locked && stuck.aside.is_none() && stuck.save().is_err() && std::fs::read_to_string(&file).unwrap() == "[1, 2");
        let told = UNREAD.lock().unwrap().as_ref().unwrap().keys().filter(|f| **f == file).count();
        assert_eq!(told, 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_person_hears_of_it_by_name() {
        let at = |name: &str| std::path::PathBuf::from(name);
        assert_eq!(said(&at("jobs.json"), None).unwrap(), "Another program is using the file with your jobs, so none will run. Quit Luma and start it again.");
        assert_eq!(said(&at("done.json"), Some(&at("done.broken.json"))).unwrap(), "The file with what counts as done is damaged. It is kept as done.broken.json.");
        assert_eq!(said(&at("recipes.json"), None).unwrap(), "Another program is using the file with your recipes, so Luma goes on without it. Quit Luma and start it again.");
        // Their pages say this.
        assert_eq!([said(&at("market.json"), Some(&at("market.broken.json"))), said(&at("permits.json"), None)], [None, None]);
    }
}
