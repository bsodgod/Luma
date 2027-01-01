//! What the window remembers between runs. The conversations themselves are OMP's.

use crate::{hub, keep};
use crate::notice::Notices;
use crate::omp::{Effort, Mode};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// Files opened or picked in the Disassembler, newest first.
    pub recent_binaries: Vec<String>,
    /// The window stays over other windows.
    pub on_top: bool,
    /// The folder chats work in.
    pub project: Option<String>,
    pub projects: Vec<String>,
    /// The routes are still those Luma came with; mixed ones take their place once there are models for them.
    pub first_routes: bool,
    /// Routes where the person picked an account that is paid by use though its maker's plan has the model too.
    pub keyed: BTreeSet<String>,
    /// The model new chats start with, as "provider/model". A plan that has it goes first all the same.
    pub model: String,
    /// How hard the models of new chats think.
    pub effort: Effort,
    /// The chat is shown next to the other pages, this wide.
    pub beside: bool,
    pub beside_wide: f32,
    /// How much of the page the chat of an agent takes beside the swarm, from 0 to 1. Half, if it was never moved.
    pub agent_wide: f32,
    /// What Windows says about chats that are not on screen.
    pub notices: Notices,
    /// The groups of the sidebar that are folded, by name.
    pub folded: BTreeSet<String>,
    /// The computer does not go to sleep while a model works.
    pub awake: bool,
    /// Closing the window leaves Luma next to the clock, and whether it has said so once.
    pub tray: bool,
    pub tray_told: bool,
    /// Newest first.
    pub chats: Vec<Known>,
    /// Shortcuts that were changed, by name; an empty one is unbound.
    pub keys: BTreeMap<String, String>,
    pub phone: crate::phone::Kept,
    /// How speech is written down.
    pub talking: crate::voice::Talking,
    /// The file is there, but could not be read. It stays as it is.
    #[serde(skip)]
    locked: bool,
    /// The file was damaged when Luma started. This is what the person has to know about it.
    #[serde(skip)]
    pub lost: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    pub id: String,
    pub title: String,
    pub project: String,
    pub model: String,
    /// The person picked that model on an account that is paid by use, though its maker's plan has it too.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keyed: bool,
    pub mode: Mode,
    pub effort: Effort,
    /// Whether its model answers faster and dearer, if the person picked that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast: Option<crate::chat::fast::Pick>,
    /// Stays at the top of the list.
    pub pinned: bool,
    /// Its last message is not the person's own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub foreign: bool,
    /// The swarm it belongs to, and which of its members it is: "team-1a2b/3".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub swarm: String,
    /// The agent that it was before the person wrote to it, by its run on the Swarm page.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub agent: String,
    /// The feature that started it, by its id, if it was not the person.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub origin: String,
    /// Only that feature shows it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// An agent whose swarm leaves notes for each other.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub notes: bool,
    /// Luma's own small helper: it gets nothing that was added.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bare: bool,
    /// The old chat that it goes on with, as the history calls it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub follows: String,
    /// It is a fork without a message of its own yet: the first message of OMP's copy that it goes on without.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cut: String,
    /// Nobody said yes to paying, so it gets no account that is paid by use but its own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unpaid: bool,
    /// The person wants to see a plan first. Until they said yes, it can only look, whatever its access is.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plans: bool,
    /// The person lets its model use the apps of this computer.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub computer: bool,
    /// Its swarm works in a separate copy of the folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apart: Option<crate::apart::Apart>,
}

impl Known {
    /// The folder in which it works. For everything but files it belongs to `project`.
    pub fn place(&self) -> &str {
        self.apart.as_ref().filter(|a| a.there()).map_or(&self.project, |a| &a.place)
    }

    /// Whether the accounts that the person named in a route or in OMP come along, also those that are paid by use. The
    /// members of a swarm have one part to do, and are told to start no agents.
    pub fn takes_named(&self) -> bool {
        !self.unpaid && !self.bare && self.swarm.is_empty()
    }

    /// Who asks in it, for the history. What begins with a dot is kept apart from the person's own chats.
    pub fn asker(&self) -> String {
        match (self.swarm.is_empty(), self.hidden) {
            (false, _) => "swarm".into(),
            (true, true) => format!(".{}", self.origin),
            (true, false) if self.origin.is_empty() => "chat".into(),
            _ => self.origin.clone(),
        }
    }

    /// What the history calls it.
    pub fn called(&self) -> &str {
        if self.swarm.is_empty() { &self.id } else { &self.swarm }
    }

    /// What it may do now.
    pub fn may(&self) -> Mode {
        if self.plans { Mode::Read } else { self.mode }
    }

    /// One for the person's list of chats.
    pub fn own(&self) -> bool {
        self.swarm.is_empty() && !self.hidden
    }
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            recent_binaries: vec![],
            on_top: false,
            project: None,
            projects: vec![],
            first_routes: false,
            keyed: BTreeSet::new(),
            model: String::new(),
            effort: Effort::Auto,
            beside: false,
            beside_wide: 0.,
            agent_wide: 0.,
            notices: Notices::All,
            folded: BTreeSet::new(),
            awake: true,
            tray: true,
            tray_told: false,
            chats: vec![],
            phone: Default::default(),
            keys: BTreeMap::new(),
            talking: Default::default(),
            locked: false,
            lost: None,
        }
    }
}

fn file() -> PathBuf {
    hub::home().join("window.json")
}

fn good_copy(file: &Path) -> PathBuf {
    file.with_extension("last-good.json")
}

impl Saved {
    pub fn load() -> Self {
        Self::from(&file())
    }

    /// The last good copy takes the place of a file that makes no sense, which is kept beside it. The file itself stays
    /// until there is a new one, so that this happens again at the next start if there is no room for one now.
    fn from(file: &Path) -> Self {
        let good = good_copy(file);
        // Without the list no chat can be opened, so it is worth two seconds.
        for wait in [0, 100, 300, 600, 1000] {
            // Another program, such as a virus scanner, may hold it for a moment.
            std::thread::sleep(std::time::Duration::from_millis(wait));
            match std::fs::read(file) {
                Ok(text) => {
                    if let Ok(saved) = serde_json::from_slice(&text) {
                        let _ = hub::put(&good, &text);
                        return saved;
                    }
                    let broken = keep::aside(file, &text);
                    let _ = std::fs::copy(file, &broken);
                    let Some(copy) = std::fs::read(&good).ok().and_then(|text| serde_json::from_slice::<Self>(&text).ok()) else {
                        let lost = format!("The list of chats was damaged, and there is no good copy of it. What was said is still in the history. The damaged file is {}.", broken.display());
                        return Self { lost: Some(lost), ..Self::default() };
                    };
                    // A phone that was sent out since then must not come back with it.
                    let saved = Self { phone: Default::default(), ..copy };
                    let _ = saved.write(file);
                    let lost = "The list of chats was damaged, so Luma took its last good copy. Your newest chats may be missing from the list, and phones have to be let in again.";
                    return Self { lost: Some(lost.into()), ..saved };
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self::default(),
                Err(_) => {}
            }
        }
        let lost = "Another program is using the list of chats, so Luma could not read it. Nothing is lost. Quit Luma and start it again.";
        Self { locked: true, lost: Some(lost.into()), ..Default::default() }
    }

    /// The list of chats is all of it. One without any may be empty because its file was lost, so it does not say that a
    /// chat is gone.
    pub fn whole(&self) -> bool {
        !self.locked && self.lost.is_none() && !self.chats.is_empty()
    }

    pub fn save(&self) -> std::io::Result<()> {
        if self.locked {
            return Err(std::io::Error::other(format!("{} could not be read when Luma started, so it is left alone. Quit Luma and start it again.", file().display())));
        }
        self.write(&file())
    }

    fn write(&self, file: &Path) -> std::io::Result<()> {
        let text = serde_json::to_vec_pretty(self)?;
        keep::write(file, &text)?;
        // Luma may run for weeks, so a copy from its start alone would be too old.
        let good = good_copy(file);
        let age = std::fs::metadata(&good).and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
        if age.is_none_or(|age| age.as_secs() >= 3600) {
            let _ = keep::write(&good, &text);
        }
        Ok(())
    }

    pub fn open(&mut self, project: &str) {
        self.projects.retain(|p| p != project);
        self.projects.insert(0, project.into());
        self.projects.truncate(12);
        self.project = Some(project.into());
    }

    /// A folder has another place or name now, so its chats go on there.
    pub fn moved(&mut self, from: &str, to: &str) {
        let folders = self.chats.iter_mut().map(|c| &mut c.project).chain(&mut self.projects);
        folders.filter(|p| *p == from).for_each(|p| *p = to.into());
    }

    /// Puts a chat first, adding it if it is new.
    pub fn touch(&mut self, chat: Known) {
        self.chats.retain(|c| c.id != chat.id);
        self.chats.insert(0, chat);
    }
}

#[cfg(test)]
mod tests {
    use super::{Known, Saved};
    use crate::omp::Mode;
    use std::os::windows::fs::OpenOptionsExt as _;

    #[test]
    fn a_chat_that_plans_may_only_look() {
        for mode in Mode::ALL {
            let chat = |plans| Known { mode, plans, ..Known::default() };
            assert_eq!((chat(true).may(), chat(false).may(), chat(true).mode), (Mode::Read, mode, mode));
        }
        let kept = |plans| serde_json::to_string(&Known { plans, ..Known::default() }).unwrap();
        assert!(!kept(false).contains("plans") && serde_json::from_str::<Known>(&kept(true)).unwrap().plans);
        assert!(!serde_json::from_str::<Known>("{}").unwrap().plans);
    }

    #[test]
    fn a_list_of_chats_in_use_is_left_alone() {
        let folder = std::env::temp_dir().join(format!("luma-saved-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("window.json");
        Saved { chats: vec![Known { title: "The parser".into(), ..Known::default() }], ..Saved::default() }.write(&file).unwrap();
        let before = std::fs::read(&file).unwrap();
        let held = std::fs::File::options().read(true).share_mode(0).open(&file).unwrap();
        let none = Saved::from(&file);
        assert!(none.locked && !none.whole() && none.save().is_err() && none.lost.is_some_and(|why| why.contains("Nothing is lost")));
        drop(held);
        assert!(std::fs::read(&file).unwrap() == before && Saved::from(&file).whole());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_list_of_chats_comes_back_from_its_last_good_copy() {
        let folder = std::env::temp_dir().join(format!("luma-saved-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("window.json");
        let named = |title: &str| Known { title: title.into(), ..Known::default() };
        let titles = |saved: &Saved| saved.chats.iter().map(|c| c.title.clone()).collect::<Vec<_>>();
        assert!(Saved::from(&file).lost.is_none());
        // Nothing to take its place yet.
        std::fs::write(&file, [0; 600]).unwrap();
        let none = Saved::from(&file);
        assert!(!none.whole() && none.chats.is_empty() && none.lost.unwrap().contains("window.broken.json") && folder.join("window.broken.json").exists());
        // Nothing was saved in between.
        assert!(!Saved::from(&file).whole());
        let phone = serde_json::from_str(r#"{ "on": true, "phones": [{ "name": "Old one" }] }"#).unwrap();
        Saved { chats: vec![named("The parser")], phone, ..Saved::default() }.write(&file).unwrap();
        let fine = Saved::from(&file);
        assert!(fine.whole() && titles(&fine) == ["The parser"]);
        // What a power cut leaves.
        std::fs::write(&file, [0; 600]).unwrap();
        let back = Saved::from(&file);
        assert!(!back.whole() && titles(&back) == ["The parser"] && back.lost.is_some());
        assert!(!serde_json::to_string(&back.phone).unwrap().contains("Old one"));
        // Another damage does not take the place of the first one.
        std::fs::write(&file, "{ half").unwrap();
        Saved::from(&file);
        let broken = std::fs::read_dir(&folder).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().starts_with("window.broken")).count();
        assert_eq!((broken, std::fs::read(folder.join("window.broken.json")).unwrap()), (2, vec![0; 600]));
        // It is said once, and the list is there from then on.
        let again = Saved::from(&file);
        assert!(again.whole() && titles(&again) == ["The parser"]);
        // The copy follows once it is an hour old.
        let good = || titles(&serde_json::from_slice(&std::fs::read(folder.join("window.last-good.json")).unwrap()).unwrap());
        let more = Saved { chats: vec![named("The lexer"), named("The parser")], ..Saved::default() };
        more.write(&file).unwrap();
        assert_eq!(good(), ["The parser"]);
        let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(3700);
        std::fs::File::options().write(true).open(folder.join("window.last-good.json")).unwrap().set_modified(earlier).unwrap();
        more.write(&file).unwrap();
        assert_eq!(good(), ["The lexer", "The parser"]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_chats_of_a_moved_folder_go_along() {
        let chat = |project: &str| Known { project: project.into(), ..Default::default() };
        let mut saved = Saved { projects: vec!["a".into(), "b".into()], chats: vec![chat("a"), chat("b"), chat("a")], ..Default::default() };
        saved.moved("a", "c");
        assert!(saved.projects == ["c", "b"] && saved.chats.iter().map(|c| c.project.as_str()).eq(["c", "b", "c"]));
        saved.moved("b", "b");
        assert!(saved.projects == ["c", "b"]);
    }
}
