//! The keys of the page: J and K go from line to line, Enter opens one, Y and N answer its question, and S sets it aside.

use super::{PAGE, Row};
use crate::Luma;
use crate::omp::{Ask, Kind};
use gpui_kit::*;
use std::time::{Duration, Instant};

/// A question has to be on screen this long before a key can answer it, or the key was meant for the one before it. Windows
/// repeats a key that is held down at least this often.
const REST: Duration = Duration::from_millis(1100);

/// A row as it was last drawn.
pub struct Drawn {
    /// Its place among what scrolls.
    pub at: usize,
    pub id: String,
    pub ask: Option<Shown>,
}

/// The question that stood in it.
#[derive(Clone)]
pub struct Shown {
    pub chat: String,
    pub id: String,
    pub since: Instant,
    /// None of its words have to be scrolled to.
    pub whole: bool,
}

/// What a key does with the question of the marked row.
#[derive(Debug, PartialEq)]
enum Reply {
    /// One of its options.
    Pick(usize),
    /// Some of it is not in sight.
    Show,
    Say(&'static str),
    Wait,
}

/// The answer is only given to a question that was read, or could have been.
fn reply(ask: Option<&Ask>, yes: bool, whole: bool, in_sight: bool, rested: bool) -> Reply {
    let Some(ask) = ask else { return Reply::Say("Answered already.") };
    match () {
        _ if !matches!(ask.kind, Kind::Approval | Kind::YesNo) || ask.options.len() < 2 => Reply::Say("This needs more than a yes or no. Enter opens it."),
        _ if !whole => Reply::Say("There is more to read. Scroll through it and use its buttons."),
        _ if !in_sight => Reply::Show,
        _ if !rested => Reply::Wait,
        _ => Reply::Pick(if yes { 0 } else { ask.options.len() - 1 }),
    }
}

/// Whether a key can answer now. Each press starts the time anew, so a key that is held down answers once.
fn rested(shown: Duration, pressed: Option<Duration>) -> bool {
    shown >= REST && pressed.is_none_or(|ago| ago >= REST)
}

pub fn listen(window: &mut Window, cx: &mut Context<Luma>) -> Subscription {
    let (view, own) = (cx.weak_entity(), window.window_handle());
    cx.intercept_keystrokes(move |event, window, cx| {
        if window.window_handle() == own && view.update(cx, |this, cx| this.work_key(&event.keystroke, window, cx)).unwrap_or(false) {
            cx.stop_propagation();
        }
    })
}

impl Luma {
    /// True when the key was for the list. Nothing else may have the focus then, neither a text box nor a button.
    fn work_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.page != PAGE || self.dialog_open || self.palette.is_some() || key.modifiers.modified() {
            return false;
        }
        if key.key == "escape" && self.parts.work.text.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
            return true;
        }
        if !self.focus.is_focused(window) {
            return false;
        }
        let marked = self.parts.work.marked.clone();
        match (key.key.as_str(), marked) {
            ("j" | "down", _) => self.mark(true, cx),
            ("k" | "up", _) => self.mark(false, cx),
            ("enter", Some(id)) => self.open_work(&id, window, cx),
            ("y" | "n", Some(id)) => self.answer_marked(&id, key.key == "y", window, cx),
            ("s", Some(id)) => {
                // What a feature has there cannot be set aside.
                if self.rows().iter().any(|r| r.id == id && r.of.is_empty()) {
                    self.later_ask(&id, window, cx);
                }
            }
            (_, Some(_)) => {
                // Words meant for a text box must not end in an answer.
                self.parts.work.marked = None;
                cx.notify();
                return false;
            }
            _ => return false,
        }
        true
    }

    fn mark(&mut self, down: bool, cx: &mut Context<Self>) {
        let w = &mut self.parts.work;
        let drawn = w.drawn.borrow();
        let now = drawn.iter().position(|d| Some(&d.id) == w.marked.as_ref());
        let next = match now {
            None => 0,
            Some(i) if down => (i + 1).min(drawn.len().saturating_sub(1)),
            Some(i) => i.saturating_sub(1),
        };
        if let Some(d) = drawn.get(next) {
            w.scroll.scroll_to_item(if next == 0 { 0 } else { d.at });
            w.marked = Some(d.id.clone());
        }
        cx.notify();
    }

    fn answer_marked(&mut self, id: &str, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let pressed = self.parts.work.answered.replace(Instant::now());
        let w = &self.parts.work;
        let Some((at, shown)) = w.drawn.borrow().iter().find(|d| d.id == id).map(|d| (d.at, d.ask.clone())) else { return };
        let Some(shown) = shown else { return };
        let ask = self.questions().find(|(k, ask)| k.id == shown.chat && ask.id == shown.id).map(|(_, ask)| ask.clone());
        let (view, own) = (w.scroll.bounds(), w.scroll.bounds_for_item(at));
        let in_sight = own.is_some_and(|b| b.top() >= view.top() - px(1.) && b.bottom() <= view.bottom() + px(1.));
        // One that is higher than the page never comes into sight as a whole.
        let whole = shown.whole && own.is_none_or(|b| b.size.height <= view.size.height);
        match reply(ask.as_ref(), yes, whole, in_sight, rested(shown.since.elapsed(), pressed.map(|at| at.elapsed()))) {
            Reply::Pick(i) => {
                if let Some(ask) = &ask {
                    self.answer(ask, ask.options.get(i).map(String::as_str), cx);
                }
            }
            Reply::Show => w.scroll.scroll_to_item(at),
            Reply::Say(what) => self.say(what, window, cx),
            Reply::Wait => {}
        }
        cx.notify();
    }

    /// Notes what a row shows for the keys. A question that stood there before keeps its time.
    pub(super) fn drawn_row(&self, at: usize, row: &Row, ask: Option<&Ask>, whole: bool, before: &[Drawn]) -> Drawn {
        let since = |ask: &Ask| before.iter().filter_map(|d| d.ask.as_ref()).find(|s| s.id == ask.id && s.chat == ask.chat).map_or_else(Instant::now, |s| s.since);
        Drawn { at, id: row.id.clone(), ask: ask.map(|ask| Shown { chat: ask.chat.clone(), id: ask.id.clone(), since: since(ask), whole }) }
    }
}

#[cfg(test)]
mod tests {
    use super::{REST, Reply, reply, rested};
    use crate::form::Form;
    use crate::omp::{Ask, Kind};
    use std::time::{Duration, Instant};

    #[test]
    fn a_key_that_is_held_down_answers_once() {
        let ms = Duration::from_millis;
        assert!(rested(REST, None) && !rested(ms(300), None));
        // The next question is on screen long enough, but the key was never let go.
        assert!([250, 500, 1000].iter().all(|repeat| !rested(ms(9000), Some(ms(*repeat)))));
        assert!(rested(ms(9000), Some(ms(1500))));
    }

    #[test]
    fn a_key_answers_only_what_was_read() {
        let ask = |kind, options: &[&str]| Ask { id: "1".into(), chat: "c".into(), at: Instant::now(), text: "x".into(), options: options.iter().map(ToString::to_string).collect(), kind, call: String::new(), form: Form::default() };
        let may = ask(Kind::Approval, &["Approve", "Deny"]);
        assert_eq!(reply(Some(&may), true, true, true, true), Reply::Pick(0));
        assert_eq!(reply(Some(&may), false, true, true, true), Reply::Pick(1));
        assert_eq!(reply(Some(&may), true, true, false, true), Reply::Show);
        assert_eq!(reply(Some(&may), true, true, true, false), Reply::Wait);
        assert!(matches!(reply(Some(&may), true, false, true, true), Reply::Say(_)));
        assert!(matches!(reply(Some(&ask(Kind::Choice, &["a", "b"])), true, true, true, true), Reply::Say(_)));
        assert!(matches!(reply(None, true, true, true, true), Reply::Say(_)));
    }
}
