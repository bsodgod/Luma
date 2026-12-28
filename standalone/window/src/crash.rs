//! What went wrong when Luma ended by itself. It is written down on this PC, and the next start says so once.

use crate::{Luma, hub, refusals};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// How long the file may get, and how much of its end stays when it is longer.
const MOST: usize = 64 * 1024;
const REST: usize = 32 * 1024;

fn log(home: &Path) -> PathBuf {
    home.join("crash.log")
}

/// It lies there from a crash until the next start, or until this Luma ends as it should after all.
fn mark(home: &Path) -> PathBuf {
    home.join("crash.new")
}

/// What the mark is from that next start on, until the person has the window before them.
fn untold(home: &Path) -> PathBuf {
    home.join("crash.untold")
}

/// Whether there is a crash that the person has not heard of.
fn untold_yet(home: &Path) -> bool {
    let _ = std::fs::rename(mark(home), untold(home));
    untold(home).exists()
}

/// What went wrong, without the text it quotes, which can be the person's own and have such signs in it too. What Rust says
/// about a value that is not there quotes only code.
fn plain(message: &str) -> String {
    match message.split_once('`') {
        Some((before, rest)) if !message.starts_with("called `") => format!("{before}\u{2026}{}", rest.rsplit_once('`').map_or("", |(_, after)| after)),
        _ => message.into(),
    }
}

fn note(home: &Path, entry: &str) -> std::io::Result<()> {
    let old = std::fs::read_to_string(log(home)).unwrap_or_default();
    let kept = if old.len() + entry.len() > MOST {
        let from = old.len().saturating_sub(REST);
        // From the start of a whole line on.
        old.bytes().skip(from).position(|b| b == b'\n').map_or("", |at| &old[from + at + 1..])
    } else {
        &old
    };
    std::fs::write(log(home), format!("{kept}{entry}"))?;
    std::fs::write(mark(home), "")
}

/// From now on what goes wrong is written down. What cannot be written is let go, for nothing may go wrong here again.
pub fn listen() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let said = info.payload();
        let message = said.downcast_ref::<&str>().copied().or_else(|| said.downcast_ref::<String>().map(String::as_str)).unwrap_or("No message");
        let place = info.location().map(|at| format!(" at {}:{}", at.file(), at.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("without a name").to_string();
        let entry = format!("{} | window {} | thread {thread}{place}\n{}\n\n", refusals::date(crate::board::now()), env!("CARGO_PKG_VERSION"), plain(message));
        let _ = note(&hub::home(), &entry);
        before(info);
    }));
}

/// Luma ends as it should.
pub fn ended_well() {
    let _ = std::fs::remove_file(mark(&hub::home()));
}

/// The person has the window before them, and so what it says about a crash.
pub fn seen() {
    let _ = std::fs::remove_file(untold(&hub::home()));
}

/// Shows the file. Explorer gives no useful answer, and there is nothing to do about it.
pub fn show() {
    let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", log(&hub::home()).display())).spawn();
}

const TITLE: &str = "Luma ended by itself last time";
pub const WORDS: &str = "What went wrong is in crash.log. It stays on this PC, and can hold pieces of your text.";

impl Luma {
    /// Says it if a Luma before this one ended by itself. Windows says it too if nobody can see the window: `unseen`.
    pub fn tell_crash(&self, unseen: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !untold_yet(&hub::home()) {
            return;
        }
        if unseen {
            self.notice("crash", TITLE, WORDS, vec![], cx);
        }
        cx.defer_in(window, |this, window, cx| {
            // The strip over the message box says it, if chats were at work.
            if this.resume_tells_crash() {
                return;
            }
            let show = |_: &mut Notification, _: &mut Window, _: &mut Context<Notification>| {
                Button::new("show-crash").label("Show the file").on_click(|_, _, _| show())
            };
            window.push_notification(Notification::warning(format!("{TITLE}. {WORDS}")).action(show), cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST, log, mark, note, plain, untold, untold_yet};

    #[test]
    fn what_went_wrong_is_written_down_and_stays_short() {
        let home = std::env::temp_dir().join(format!("luma-crash-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        note(&home, "first\n\n").unwrap();
        note(&home, "second\n\n").unwrap();
        assert!(mark(&home).exists() && std::fs::read_to_string(log(&home)).unwrap() == "first\n\nsecond\n\n");
        for at in 0..200 {
            note(&home, &format!("number {at} \u{e9}{}\n\n", "x".repeat(1000))).unwrap();
        }
        let text = std::fs::read_to_string(log(&home)).unwrap();
        assert!(text.len() <= MOST && text.contains("number 199 ") && !text.contains("first"));
        assert!(text.lines().all(|line| line.is_empty() || line.starts_with("number ")));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_crash_is_told_until_the_person_was_there() {
        let home = std::env::temp_dir().join(format!("luma-crash-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        assert!(!untold_yet(&home));
        note(&home, "first\n\n").unwrap();
        // One start after the other in which nobody saw the window, and each ended as it should.
        assert!(untold_yet(&home) && !mark(&home).exists() && untold_yet(&home));
        std::fs::remove_file(untold(&home)).unwrap();
        assert!(!untold_yet(&home));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn texts_of_the_person_are_left_out() {
        assert_eq!(plain("byte index 5 is not a char boundary; it is inside 'x' of `my own words`"), "byte index 5 is not a char boundary; it is inside 'x' of \u{2026}");
        // Such a sign in the text itself does not turn it round, and neither does one that Rust cut off.
        assert_eq!(plain("byte index 5 is not a char boundary; it is inside 'x' of `my `own` words`[...]"), "byte index 5 is not a char boundary; it is inside 'x' of \u{2026}[...]");
        assert_eq!(plain("it is inside `my own words"), "it is inside \u{2026}");
        let none = "called `Option::unwrap()` on a `None` value";
        assert_eq!(plain(none), none);
        assert_eq!(plain("index out of bounds: the len is 3"), "index out of bounds: the len is 3");
    }
}
