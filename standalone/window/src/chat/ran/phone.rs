//! The same line for a phone. It can press "Try it" if phones may give full access, for that is the right to run a
//! command. It never sets one.

use super::run::Try;
use super::told::{How, Line, ended};
use crate::board::{now, wait::clock};
use crate::chat::{Chat, mild};
use crate::omp;
use crate::phone::{Back, NOT_ALL, Told, UNKNOWN, fingerprint};
use crate::squad::Squad;
use crate::Luma;
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

/// It names the folder and the command, so a phone can only run what was on its screen.
fn pressed(folder: &str, command: &str) -> Option<String> {
    fingerprint(&format!("{folder}\n{command}"))
}

/// What came of the last try, in a line.
fn outcome(t: &Try, now: u64) -> String {
    let (command, at) = (mild(&omp::plain(&t.command)), clock(t.at, now));
    match t.ended {
        None => format!("Running {command} since {at}."),
        Some(_) if t.stopped => format!("You stopped {command}."),
        Some((code, took)) => format!("After that you ran {command}, at {at}. It {}.", ended(if code == Some(0) { How::Worked } else { How::Failed(code) }, took)),
    }
}

impl Luma {
    fn ran_card(&self, line: Option<Line>, folder: Option<&str>) -> Option<Value> {
        let try_it = folder.and_then(|folder| {
            let (all, given) = (self.phone_gives_all(), self.parts.ran.command(folder));
            let last = self.parts.ran.tried(folder);
            let runs = last.is_some_and(Try::runs);
            let key = given.filter(|_| all && !runs && self.ran_waits(folder).is_none()).and_then(|command| pressed(folder, command));
            (key.is_some() || last.is_some()).then(|| {
                json!({
                    "key": key, "command": given.map(|c| mild(&omp::plain(c))), "stop": runs && all,
                    "last": last.map(|t| outcome(t, now())), "lines": last.filter(|t| !t.stopped).map(|t| mild(&t.lines())).filter(|l| !l.is_empty()),
                })
            })
        });
        let (warn, text) = line.map(|line| (line.warn.as_deref().map(mild), Line { warn: None, ..line }.plain())).unwrap_or_default();
        (warn.is_some() || !text.is_empty() || try_it.is_some()).then(|| json!({ "warn": warn, "text": mild(&text), "try": try_it }))
    }

    /// Adds to the messages of a chat what stands under them.
    pub fn ran_told(&self, chat: &Chat, messages: &mut [Told]) {
        let last = Self::ran_place(chat);
        for (at, told) in messages.iter_mut().enumerate() {
            let here = last == Some(at);
            told.ran = self.ran_card(self.ran_line(chat, at, here), Some(chat.known.project.as_str()).filter(|_| here));
        }
    }

    pub fn ran_told_swarm(&self, s: &Squad) -> Option<Value> {
        self.ran_swarm_line(s).and_then(|line| self.ran_card(Some(line), Some(&s.project)))
    }

    pub(super) fn ran_from_phone(&mut self, what: &str, with: &Value, back: Back, _: &mut Window, cx: &mut Context<Self>) {
        let word = |key: &str| with[key].as_str().unwrap_or_default();
        let of_chat = self.chats.iter().find(|c| c.known.id == word("chat")).filter(|c| Self::ran_place(c).is_some()).map(|c| c.known.project.clone());
        let of_swarm = || self.board.find(word("swarm")).filter(|s| self.ran_swarm_line(s).is_some()).map(|s| s.project.clone());
        let Some(folder) = of_chat.or_else(of_swarm) else { return back.no("There is nothing to try here any more.") };
        if !self.phone_gives_all() {
            return back.no(NOT_ALL);
        }
        match what {
            // Only the command that was read there.
            "try" if self.parts.ran.command(&folder).and_then(|c| pressed(&folder, c)).as_deref() != Some(word("key")) => back.no("The command of this folder is another one by now. Look at it and press again."),
            "try" => back.done(self.ran_begin(&folder, cx)),
            "stop" => {
                self.ran_stop(&folder, cx);
                back.done(Ok(()));
            }
            _ => back.no(UNKNOWN),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pressed;

    #[test]
    fn a_press_is_for_one_command_in_one_folder() {
        assert_eq!(pressed("D:/a", "cargo test"), pressed("D:/a", "cargo test"));
        assert_ne!(pressed("D:/a", "cargo test"), pressed("D:/a", "cargo run"));
        assert_ne!(pressed("D:/a", "cargo test"), pressed("D:/b", "cargo test"));
        assert!(pressed("D:/a", "cargo test").is_some_and(|key| !key.contains("cargo")));
    }
}
