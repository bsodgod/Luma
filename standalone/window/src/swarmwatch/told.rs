//! The same on the phone.

use super::view::{FILES, came_late, clash_line, form_words, known, pairs, reached, tell_label, tells, to_all};
use super::{GONE, LONGEST};
use crate::Luma;
use crate::board::first_line;
use crate::chat::mild;
use crate::omp::Mode;
use crate::phone::{Back, NOT_ALL, UNKNOWN};
use crate::squad::{Hears, Squad};
use gpui_kit::{Context, Window};
use serde_json::{Value, json};

/// Notes that go to a phone, the latest ones.
const NOTES: usize = 30;
/// Things said to one that go to a phone, and letters of each: the page shows one line.
const SAID: usize = 3;
const LINE: usize = 200;

/// The start of what the person said.
fn brief(text: &str) -> String {
    mild(&first_line(text).chars().take(LINE).collect::<String>())
}

/// The latest of a list.
fn latest<T>(all: &[T], most: usize) -> &[T] {
    &all[all.len().saturating_sub(most)..]
}

/// What the phone's page for writing says, or nothing if there is nobody to hear it.
fn form(s: &Squad, who: Option<usize>) -> Value {
    form_words(s, who).map_or(Value::Null, |(title, about, yes)| json!({ "title": title, "about": about, "yes": yes }))
}

impl Luma {
    pub fn watch_told(&self, s: &Squad) -> Value {
        let hears = |who: usize| matches!(s.hears(who), Hears::Soon | Hears::Later);
        let all = (1..=s.agents.len()).any(hears).then(|| form(s, None));
        let clashes = self.parts.swarmwatch.clashes.get(&s.id).map(|all| pairs(s, all)).unwrap_or_default();
        let clashes: Vec<_> = clashes.iter().map(|both| json!({ "file": both[0].place, "text": clash_line(s, both, FILES), "tell": tells(s, both[0]), "known": known(s, both[0]) })).collect();
        let notes: Vec<_> = latest(&s.notes, NOTES).iter().map(|n| json!({ "by": s.member(n.by).map(|m| &m.title), "text": mild(&n.text) })).collect();
        let said: Vec<_> = latest(&to_all(s), SAID).iter().map(|(_, text, far)| json!({ "text": brief(text), "far": far })).collect();
        json!({ "tell": all, "said": said, "clashes": clashes, "notes": notes, "noted": s.notes.len() })
    }

    pub fn watch_told_member(&self, s: &Squad, who: usize) -> Value {
        let sign = self.watch_sign(s, who);
        let own: Vec<_> = s.said.iter().filter(|w| w.who == who && !w.all).collect();
        let said: Vec<_> = latest(&own, SAID).iter().map(|w| {
            let (far, lost) = reached(s, w);
            json!({ "text": brief(&w.text), "far": far, "lost": lost })
        }).collect();
        // With another path in them they would come back as other words than the person's.
        let late = Some(came_late(s, who)).filter(|text| mild(text) == *text).unwrap_or_default();
        json!({ "tell": form(s, Some(who)), "late": late, "label": tell_label(s, who), "sign": sign.map(|sign| sign.text()), "nudge": sign.is_some_and(|sign| sign.nudge().is_some()), "said": said })
    }

    pub(super) fn watch_from_phone(&mut self, what: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let id = with["id"].as_str().unwrap_or_default().to_string();
        let Some(s) = self.board.find(&id) else { return back.no(GONE) };
        let who = with["who"].as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n <= s.agents.len());
        // What sets agents to work with full access needs the same yes from the PC as a new swarm with it.
        if (s.mode == Mode::Full || s.members().any(|m| m.mode == Some(Mode::Full))) && !self.phone_gives_all() {
            return back.no(NOT_ALL);
        }
        let done = match (what, who) {
            ("tell", _) if with["who"] != Value::Null && who.is_none() => Err(UNKNOWN.into()),
            ("tell", _) => {
                let text = with["text"].as_str().unwrap_or_default();
                // The person agreed to what the button said, and that may be another thing by now.
                if form(s, who)["yes"] != with["yes"] {
                    return back.no("The agent has moved on meanwhile. Look at it again.");
                }
                if text.chars().count() > LONGEST {
                    return back.no("This is too long from a phone.");
                }
                self.watch_tell(&id, who, text, window, cx)
            }
            ("nudge", Some(who)) => self.watch_nudge(&id, who, window, cx),
            ("warn", _) => self.watch_warn(&id, with["file"].as_str().unwrap_or_default(), window, cx),
            _ => Err(UNKNOWN.into()),
        };
        back.done(done.map_err(|why| mild(&why)));
    }
}

#[cfg(test)]
mod tests {
    use super::{LINE, brief, latest};

    #[test]
    fn a_phone_gets_only_the_start_of_what_was_said_and_the_latest_of_it() {
        assert_eq!((brief("use tabs\nand more"), brief(&"\u{e4}".repeat(5000)).chars().count()), ("use tabs".into(), LINE));
        assert_eq!((latest(&[1, 2, 3, 4], 3), latest(&[1], 3), latest::<u8>(&[], 3)), (&[2, 3, 4][..], &[1][..], &[][..]));
    }
}
