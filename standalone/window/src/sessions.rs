//! OMP's own copy of a conversation: a file with all tool results, and a folder beside it for what was too long for that.

use crate::bringin::size as size_text;
use crate::features::{BARE, Feature};
use crate::keep::Kept;
use crate::undo::weight;
use crate::{Luma, hub, versus};
use gpui_kit::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs::{self, DirEntry};
use std::io::{BufRead as _, BufReader};
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const FEATURE: Feature = Feature { id: "sessions", start: Some(Luma::sessions_start), ..BARE };

/// When a link to an OMP ends, it has three seconds to save what it has. So nothing is deleted earlier.
const LATER: Duration = Duration::from_secs(4);
const TRIES: usize = 5;

/// What still has to go, and whether the person asked for that. It is kept, as Luma may end before it is done.
pub struct Sessions {
    due: Kept<BTreeMap<String, bool>>,
}

impl Sessions {
    pub fn new() -> Self {
        Self { due: Kept::load("sessions") }
    }
}

/// What the person has to know of a chat before it goes for good.
#[derive(Default)]
struct Loss {
    /// How many bytes OMP's copy has.
    copy: u64,
    pictures: bool,
    /// How many answers side by side began as a copy of it.
    copies: usize,
    unsent: bool,
}

fn root(agent: &Path) -> PathBuf {
    agent.join("sessions")
}

/// What a folder has, without links.
fn inside(folder: &Path) -> impl Iterator<Item = (DirEntry, bool)> + use<> {
    fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| Some((e.file_type().ok().filter(|t| !t.is_symlink())?.is_dir(), e))).map(|(dir, e)| (e, dir))
}

/// Whether this is a time as OMP writes it in front of an id.
fn time(text: &str) -> bool {
    const LIKE: &str = "0000-00-00T00-00-00-000Z";
    text.len() == LIKE.len() && text.bytes().zip(LIKE.bytes()).all(|(is, like)| if like == b'0' { is.is_ascii_digit() } else { is == like })
}

/// What there is of one conversation. Only a whole id finds something.
fn files(root: &Path, id: &str) -> Vec<PathBuf> {
    if !uuid::Uuid::try_parse(id).is_ok_and(|known| known.to_string() == id) {
        return vec![];
    }
    let of_it = |name: &str, dir: bool| {
        let Some((at, rest)) = name.split_once('_') else { return false };
        let Some(end) = rest.strip_prefix(id).filter(|_| time(at)) else { return false };
        if dir { end.is_empty() } else { end == ".jsonl" || end.starts_with(".jsonl.") }
    };
    let projects = inside(root).filter(|(_, dir)| *dir);
    projects.flat_map(|(project, _)| inside(&project.path())).filter(|(e, dir)| e.file_name().to_str().is_some_and(|name| of_it(name, *dir))).map(|(e, _)| e.path()).collect()
}

fn bytes(files: &[PathBuf]) -> u64 {
    files.iter().map(|path| if path.is_dir() { weight(path) } else { path.metadata().map_or(0, |m| m.len()) }).sum()
}

/// OMP puts pictures in a store of their own, where all chats share them. Only their names stand in the conversation.
fn has_pictures(files: &[PathBuf]) -> bool {
    let lines = files.iter().filter_map(|path| fs::File::open(path).ok()).flat_map(|file| BufReader::new(file).split(b'\n').map_while(Result::ok));
    lines.into_iter().any(|line| String::from_utf8_lossy(&line).contains("blob:sha256:"))
}

fn question(l: &Loss) -> String {
    let mut all = vec![];
    if l.copy > 0 {
        all.push(format!("OMP's copy of it goes too ({}), with all its tool results.", size_text(l.copy)));
    }
    match l.copies {
        0 => {}
        1 => all.push("An answer side by side that began as a copy of it goes too.".into()),
        n => all.push(format!("{n} answers side by side that began as copies of it go too.")),
    }
    all.push("That cannot be undone. Its messages stay in the Vault's history until you forget them there.".into());
    if l.pictures {
        all.push("Its pictures stay with OMP, as other chats can have the same ones.".into());
    }
    if l.unsent {
        all.push("What you wrote but did not send is lost.".into());
    }
    all.join(" ")
}

/// Deletes one conversation, unless a program still has it open. Says whether it is gone.
fn delete(root: &Path, id: &str) -> bool {
    let all = files(root, id);
    let free = |path: &PathBuf| path.is_dir() || fs::File::options().write(true).share_mode(0).open(path).is_ok();
    all.iter().all(free) && all.iter().filter(|path| if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }.is_err()).count() == 0
}

/// Deletes what OMP cleared out of a conversation. It keeps that under the same id in the folder for `passing` files.
fn delete_cleared(passing: &Path, id: &str) -> bool {
    let at = passing.join("omp-local").join(id);
    !uuid::Uuid::try_parse(id).is_ok_and(|known| known.to_string() == id) || !at.is_dir() || fs::remove_dir_all(at).is_ok()
}

/// Whether OMP still has this conversation. For the background.
pub fn kept(agent: &Path, id: &str) -> bool {
    !files(&root(agent), id).is_empty()
}

/// The folder with what the helpers of a conversation said, if it had any. For the background.
pub fn beside(agent: &Path, id: &str) -> Option<PathBuf> {
    files(&root(agent), id).into_iter().find(|path| path.is_dir())
}

/// How many bytes all conversations take in OMP's folder `agent`. For the background.
pub fn size(agent: &Path) -> u64 {
    weight(&root(agent))
}

impl Luma {
    fn sessions_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let due = self.parts.sessions.due.now.keys().cloned().collect();
        self.sweep(due, window, cx);
    }

    /// Deletes OMP's copies of these conversations soon. One that is still in use then has its next turn when Luma starts.
    pub fn forget_sessions(&mut self, ids: Vec<String>, asked: bool, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        self.parts.sessions.due.now.extend(ids.iter().map(|id| (id.clone(), asked)));
        self.keep_due(window, cx);
        self.sweep(ids, window, cx);
    }

    fn keep_due(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.parts.sessions.due.save() {
            self.fail(why, window, cx);
        }
    }

    fn sweep(&self, mut ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..TRIES {
                cx.background_executor().timer(LATER).await;
                // One that the person opened again from the history stays.
                let Ok(mut gone) = this.update(cx, |this, _| ids.extract_if(.., |id| this.saved.chats.iter().any(|c| c.id == *id)).collect::<Vec<_>>()) else { return };
                let (over, left): (Vec<_>, Vec<_>) = cx.background_spawn(async move { ids.into_iter().partition(|id| delete(&root(&hub::agent()), id) && delete_cleared(&std::env::temp_dir(), id)) }).await;
                gone.extend(over);
                ids = left;
                let kept = this.update_in(cx, |this, window, cx| {
                    if !gone.is_empty() {
                        this.parts.sessions.due.now.retain(|id, _| !gone.contains(id));
                        this.keep_due(window, cx);
                    }
                });
                if kept.is_err() || ids.is_empty() {
                    return;
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                if ids.iter().any(|id| this.parts.sessions.due.now.get(id) == Some(&true)) {
                    this.fail("OMP's copy of a chat that you deleted is still there, as something has it open. Luma tries again when it starts the next time.".into(), window, cx);
                }
            });
        })
        .detach();
    }

    /// Helpers of a feature do not go on after a restart, so their chats leave the list.
    pub fn drop_helpers(&mut self, origin: &str, window: &mut Window, cx: &mut Context<Self>) {
        let left: Vec<String> = self.saved.chats.extract_if(.., |c| c.hidden && c.origin == origin).map(|c| c.id).collect();
        if !left.is_empty() {
            self.save(window, cx);
            self.forget_sessions(left, false, window, cx);
        }
    }

    /// Those of these answers side by side that the person did not go on with. The others are chats of their own.
    fn still_hidden(&self, chats: &[String]) -> Vec<String> {
        chats.iter().filter(|id| self.saved.chats.iter().any(|c| c.id == **id && c.hidden && c.origin == versus::ID)).cloned().collect()
    }

    /// Deletes a chat with OMP's copy of it, once the person agreed. The runs of jobs and the items of lists open theirs
    /// again, so one of those stays.
    pub fn delete_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        const DEAF: &str = "The history does not answer, so Luma cannot tell whether a job or a list still needs this chat. It is not deleted.";
        if let Some(job) = self.job_in(id) {
            return self.fail(format!("The job “{job}” goes on in this chat, so it is not deleted. Remove the job first, on the page Jobs."), window, cx);
        }
        let Some((free, copies)) = self.history.ask(json!({ "op": "chats_free", "chats": [id] })).zip(self.history.ask(json!({ "op": "versus_copies", "chat": id }))) else {
            return self.fail(DEAF.into(), window, cx);
        };
        let id = id.to_string();
        let of = id.clone();
        let copy = cx.background_spawn(async move {
            let files = files(&root(&hub::agent()), &of);
            (bytes(&files), has_pictures(&files))
        });
        cx.spawn_in(window, async move |this, cx| {
            let (free, copies, (copy, pictures)) = (free.await, copies.await, copy.await);
            let _ = this.update_in(cx, |this, window, cx| {
                let said = free.ok().zip(copies.ok()).and_then(|(free, copies)| Some((free["data"].as_array()?.contains(&json!(id)), serde_json::from_value::<Vec<String>>(copies["data"].clone()).ok()?)));
                let Some((free, copies)) = said else { return this.fail(DEAF.into(), window, cx) };
                if !free {
                    return this.fail("A job or a list still leads to this chat, so it is not deleted. You can remove it from the list.".into(), window, cx);
                }
                let unsent = this.chats.iter().any(|c| c.known.id == id && this.wrote(c, cx));
                let text = question(&Loss { copy, pictures, copies: this.still_hidden(&copies).len(), unsent });
                let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    // It may have begun to work since the question was asked.
                    if this.chats.iter().any(|c| c.known.id == id && c.running()) {
                        return this.fail("This chat is at work. Stop it first.".into(), window, cx);
                    }
                    this.still_hidden(&copies).iter().for_each(|copy| this.drop_chat(copy, window, cx));
                    this.remove_chat(&id, window, cx);
                    this.forget_sessions(vec![id.clone()], true, window, cx);
                };
                this.confirm("Delete this chat for good?", text, "Delete", act, cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Loss, bytes, delete, delete_cleared, files, has_pictures, kept, question, time};
    use std::fs;
    use std::path::{Path, PathBuf};

    const ONE: &str = "e7761de5-a1fb-42bd-8acc-9a0b0279a6d1";
    const TWO: &str = "e7761de5-a1fb-42bd-8acc-9a0b0279a6d2";
    const AT: &str = "2026-12-25T10-37-59-019Z";

    struct Place(PathBuf);

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Place {
        /// Two conversations in one folder, and one of them has parts beside its file.
        fn new() -> Self {
            let place = Self(std::env::temp_dir().join(format!("luma-sessions-{}", uuid::Uuid::new_v4().simple())));
            for name in [format!("{AT}_{ONE}.jsonl"), format!("{AT}_{ONE}.jsonl.bak"), format!("{AT}_{ONE}/1.txt"), format!("{AT}_{TWO}.jsonl"), format!("{ONE}.jsonl"), format!("mine_{ONE}.jsonl"), format!("{AT}_{ONE}.txt")] {
                place.put(&format!("root/-work/{name}"));
            }
            place
        }

        fn root(&self) -> PathBuf {
            self.0.join("root")
        }

        fn put(&self, name: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
    }

    fn named(root: &Path, id: &str) -> Vec<String> {
        let mut all: Vec<String> = files(root, id).iter().map(|p| p.file_name().unwrap().to_string_lossy().replace(id, "").replace(AT, "")).collect();
        all.sort();
        all
    }

    #[test]
    fn only_a_whole_id_finds_what_there_is_of_a_conversation() {
        let place = Place::new();
        assert_eq!(named(&place.root(), ONE), ["_", "_.jsonl", "_.jsonl.bak"]);
        assert_eq!(named(&place.root(), TWO), ["_.jsonl"]);
        fs::rename(place.root(), place.0.join("sessions")).unwrap();
        assert_eq!([ONE, TWO, &ONE.replace('a', "b")].map(|id| kept(&place.0, id)), [true, true, false]);
        fs::rename(place.0.join("sessions"), place.root()).unwrap();
        for id in ["", "*", "..", &ONE[..20], &ONE.replace('-', ""), &ONE.to_uppercase(), &format!("{{{ONE}}}"), &format!("..\\-work\\{ONE}")] {
            assert_eq!(files(&place.root(), id), [PathBuf::new(); 0], "{id}");
        }
        assert!(time(AT) && !time("2026-12-25") && !time("2026-12-25T10-37-59-019X") && !time(&"é".repeat(12)));
    }

    #[test]
    fn the_question_says_what_is_lost() {
        let all = Loss { copy: 12_300_000, pictures: true, copies: 2, unsent: true };
        assert_eq!(question(&all), "OMP's copy of it goes too (12 MB), with all its tool results. 2 answers side by side that began as copies of it go too. That cannot be undone. Its messages stay in the Vault's history until you forget them there. Its pictures stay with OMP, as other chats can have the same ones. What you wrote but did not send is lost.");
        assert!(question(&Loss { copies: 1, ..Loss::default() }).starts_with("An answer side by side that began as a copy of it goes too. That cannot"));
        assert_eq!(question(&Loss::default()), "That cannot be undone. Its messages stay in the Vault's history until you forget them there.");
    }

    #[test]
    fn it_is_seen_whether_a_conversation_has_pictures() {
        let place = Place::new();
        assert!(!has_pictures(&files(&place.root(), ONE)));
        fs::write(place.root().join(format!("-work/{AT}_{ONE}.jsonl")), b"{}\n\xff\n{\"data\":\"blob:sha256:0f\"}\n").unwrap();
        assert!(has_pictures(&files(&place.root(), ONE)) && !has_pictures(&files(&place.root(), TWO)));
    }

    #[test]
    fn a_conversation_goes_whole_and_leaves_the_others() {
        let place = Place::new();
        assert_eq!(bytes(&files(&place.root(), ONE)), 3);
        assert!(delete(&place.root(), ONE));
        assert_eq!(files(&place.root(), ONE).len(), 0);
        let left = fs::read_dir(place.root().join("-work")).unwrap().count();
        assert_eq!((named(&place.root(), TWO).len(), left), (1, 4));
        // There is nothing more to do for one that is not there.
        assert!(delete(&place.root(), ONE) && delete(&place.root(), "..") && place.root().is_dir());
    }

    #[test]
    fn what_was_cleared_out_of_a_conversation_goes_with_it() {
        let place = Place::new();
        [ONE, TWO].iter().for_each(|id| place.put(&format!("omp-local/{id}/0.log")));
        assert!(["", "..", "*", &ONE[..20]].into_iter().all(|id| delete_cleared(&place.0, id)) && place.0.join("omp-local").join(ONE).is_dir());
        assert!(delete_cleared(&place.0, ONE) && delete_cleared(&place.0, ONE));
        assert_eq!([ONE, TWO].map(|id| place.0.join("omp-local").join(id).is_dir()), [false, true]);
    }

    #[test]
    fn what_a_program_has_open_stays_whole() {
        let place = Place::new();
        let open = fs::File::open(place.root().join(format!("-work/{AT}_{ONE}.jsonl"))).unwrap();
        assert!(!delete(&place.root(), ONE));
        assert_eq!(files(&place.root(), ONE).len(), 3);
        drop(open);
        assert!(delete(&place.root(), ONE));
    }

    #[test]
    fn no_link_is_followed() {
        let place = Place::new();
        place.put(&format!("away/{AT}_{ONE}.jsonl"));
        fs::remove_dir_all(place.root().join("-work")).unwrap();
        // A junction needs no rights, unlike other links.
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/j"]).arg(place.root().join("link")).arg(place.0.join("away")).output().unwrap();
        assert!(made.status.success() && place.root().join("link").join(format!("{AT}_{ONE}.jsonl")).is_file());
        assert_eq!(files(&place.root(), ONE).len(), 0);
        fs::remove_dir(place.root().join("link")).unwrap();
    }
}
