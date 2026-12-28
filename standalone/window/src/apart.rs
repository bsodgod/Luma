//! A separate copy of a folder, in which agents work without touching the folder itself. The person looks at what they
//! changed there, and then brings it in or throws it away. `undo` copies and compares, `changed` shows it.
//!
//! The copies lie beside Luma's own folder and not in it, for that one is closed to agents. Each has its own folder with
//! two things in it: a note of whose copy it is, and the files, in a folder that is called like the original.

use crate::hub;
use crate::undo::{BIG, FAR, FULL, Shelf, spare};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What the note is called. `folders.mjs`, `memory.mjs` and the backend look for it too, so that the Vault and the history
/// of a copy are those of the original.
const NOTE: &str = "luma-copy.txt";
/// Beside it, once nobody needs the copy any more. Only then is it deleted.
const OVER: &str = "over.txt";
/// What must be left on the disk after a copy was made.
const ROOM: u64 = 1 << 30;
/// How many of the things that are not in a copy the agents are told by name.
const NAMED: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// It is made before anybody works.
    #[default]
    Due,
    There,
    /// Its changes were brought in or thrown away. The work goes on in the folder itself.
    Over,
}

/// The copy that a swarm works in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Apart {
    pub place: String,
    pub state: State,
    /// What the folder has and the copy has not, though Git would not ignore it.
    pub lacks: Vec<String>,
}

impl Apart {
    pub fn due(id: &str, project: &str) -> Self {
        Self { place: place(&hub::home(), id, project).display().to_string(), ..Default::default() }
    }

    pub fn there(&self) -> bool {
        self.state == State::There
    }

    /// What its agents are told besides everything else.
    pub fn hint(&self, project: &str) -> String {
        let place = &self.place;
        if self.state == State::Over {
            return format!("This chat worked in a private copy of {project}, at {place}, until the person applied or discarded its changes. That copy is gone. You work in {project} itself now. Read files again before you rely on what you know of them.");
        }
        let lacks = if self.lacks.is_empty() { String::new() } else { format!(" These are missing too, because they have their own Git, are links, or are too large: {}.", named(&self.lacks)) };
        let above: Vec<_> = Path::new(project).ancestors().skip(1).flat_map(|dir| ["AGENTS.md", "CLAUDE.md"].map(|name| dir.join(name))).filter(|file| file.is_file()).map(|file| file.display().to_string()).collect();
        let above = if above.is_empty() { String::new() } else { format!(" These instructions lie above the folder and hold for you too, so read them first: {}.", above.join(", ")) };
        format!(
            "You work in a private copy of the folder {project}. The copy is your working folder, {place}, and has the files as they were when this work began, also those that were not committed. Where the person, a task or a file names something in {project}, the same file in {place} is meant. Read and change it there, and never write anything in {project}: the person looks at your changes afterwards and decides which of them go into it. The copy has no Git of its own, so run no Git command that changes something; the history can be read with git -C \"{project}\" log, show or blame. What the project's .gitignore leaves out is not in the copy, such as installed packages and build output. You may have to install or build that first, and what you make of that kind does not go back into the folder.{lacks}{above}"
        )
    }
}

fn named(all: &[String]) -> String {
    let more = all.len().saturating_sub(NAMED);
    let first = all[..all.len() - more].join(", ");
    if more > 0 { format!("{first} and {more} more") } else { first }
}

/// Where all copies lie.
pub fn root(home: &Path) -> PathBuf {
    let mut name = home.file_name().unwrap_or_default().to_os_string();
    name.push("-copies");
    home.with_file_name(name)
}

/// Where the one for this swarm or agent does.
fn place(home: &Path, id: &str, project: &str) -> PathBuf {
    root(home).join(id).join(Path::new(project).file_name().unwrap_or("folder".as_ref()))
}

/// Copies a folder, whose shelf this is. Gives what is not in the copy. For the background.
pub fn make(shelf: &Shelf, project: &str, to: &Path) -> Result<Vec<String>, String> {
    let copy = shelf.take()?;
    let own = to.parent().ok_or("This is no place for a copy.")?;
    let begin = || {
        // What is left of a try that was cut off.
        if own.exists() {
            fs::remove_dir_all(own)?;
        }
        fs::create_dir_all(to)?;
        fs::write(own.join(NOTE), project)
    };
    begin().map_err(|e| format!("Luma cannot write to {}: {e}", own.display()))?;
    if spare(to).is_some_and(|left| left < copy.bytes() + ROOM) {
        let _ = fs::remove_dir_all(own);
        return Err(FULL.into());
    }
    shelf.pour(&copy, to).inspect_err(|_| drop(fs::remove_dir_all(own)))?;
    Ok(copy.lacks())
}

/// Why there is no copy, for the person.
pub fn unmade(why: &str) -> String {
    let why = match why {
        "" => "Luma needs Git for that, and did not find it on this PC, or the folder is gone.",
        BIG => "It has more than 20,000 files or 300 MB.",
        FULL => "The disk is almost full.",
        FAR => "It is on another computer.",
        why => why,
    };
    format!("The folder cannot be copied. {why} Switch off \"Work in a copy\" to work in the folder itself.")
}

/// Says that nobody needs a copy any more. It is deleted soon, also if Luma ends before that.
pub fn over(place: &str) {
    if let Some(own) = Path::new(place).parent().filter(|own| own.join(NOTE).is_file()) {
        let _ = fs::write(own.join(OVER), "");
    }
}

/// Deletes the copies that nobody needs any more, with what `undo` keeps of them. A program that still winds down may hold
/// one of them for a moment. For the background.
pub fn sweep(home: &Path) {
    let due = || fs::read_dir(root(home)).into_iter().flatten().flatten().map(|e| e.path()).filter(|own| own.join(OVER).is_file());
    for wait in [0, 2, 5, 10] {
        if due().next().is_none() {
            return;
        }
        std::thread::sleep(Duration::from_secs(wait));
        for own in due() {
            for folder in fs::read_dir(&own).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
                if let Ok(shelf) = Shelf::open(home, &folder.to_string_lossy()) {
                    shelf.drop_all();
                }
                let _ = fs::remove_dir_all(&folder);
                if folder.exists() {
                    break;
                }
            }
            // The two notes go last, or nobody would know that the rest may go too.
            if !fs::read_dir(&own).into_iter().flatten().flatten().any(|e| e.path().is_dir()) {
                let _ = fs::remove_dir_all(&own);
            }
        }
    }
}

/// The original has another place now.
pub fn moved(place: &str, to: &str) {
    if let Some(own) = Path::new(place).parent().filter(|own| own.join(NOTE).is_file()) {
        let _ = fs::write(own.join(NOTE), to);
    }
}

/// The original of a folder that is a copy, or the folder itself.
pub fn original(home: &Path, folder: &str) -> String {
    let id = Path::new(folder).strip_prefix(root(home)).ok().and_then(|rest| rest.components().next());
    id.and_then(|id| fs::read_to_string(root(home).join(id).join(NOTE)).ok()).unwrap_or_else(|| folder.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place(PathBuf);

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_copy_is_made_known_and_swept_away() {
        let here = Place(std::env::temp_dir().join(format!("luma-{}", uuid::Uuid::new_v4())));
        let (home, project) = (here.0.join("home"), here.0.join("My work"));
        for dir in ["objects", "refs"] {
            fs::create_dir_all(project.join("lib/.git").join(dir)).unwrap();
        }
        fs::create_dir_all(project.join("node_modules")).unwrap();
        for (name, text) in [("a.txt", "a"), (".gitignore", "node_modules/\n"), ("node_modules/x", "x"), ("lib/.git/HEAD", "ref: refs/heads/main\n"), ("lib/b.txt", "b")] {
            fs::write(project.join(name), text).unwrap();
        }
        let project = project.display().to_string();
        let shelf = || Shelf::open(&home, &project).unwrap();
        let to = place(&home, "team-1", &project);
        assert!(to.ends_with("home-copies/team-1/My work"));
        // A try that was cut off is no hindrance, and what it left is gone.
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("half.txt"), "").unwrap();
        make(&shelf(), &project, &to).unwrap();
        let names = || fs::read_dir(&to).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
        assert_eq!(names(), [".gitignore", "a.txt"]);
        let place = to.display().to_string();
        assert_eq!((original(&home, &place), original(&home, &project)), (project.clone(), project.clone()));
        let own = Shelf::open(&home, &place).unwrap();
        own.take().unwrap();
        // One that is still needed stays.
        sweep(&home);
        assert!(to.exists() && own.size() > 0);
        over(&place);
        sweep(&home);
        assert!(!to.parent().unwrap().exists() && own.size() == 0 && Path::new(&project).join("a.txt").exists());
        // What is no copy is never marked.
        over(&project);
        assert!(!here.0.join(OVER).exists());
    }

    #[test]
    fn agents_are_told_what_is_missing_and_when_it_is_over() {
        let mut apart = Apart { place: r"C:\copies\team-1\work".into(), state: State::There, lacks: (0..14).map(|n| format!("lib{n}")).collect() };
        let said = apart.hint(r"Q:\none\work");
        assert!(said.contains(r"never write anything in Q:\none\work") && said.contains("lib11 and 2 more.") && !said.contains("AGENTS.md"));
        apart.state = State::Over;
        assert!(apart.hint(r"Q:\none\work").contains(r"You work in Q:\none\work itself now."));
    }
}
