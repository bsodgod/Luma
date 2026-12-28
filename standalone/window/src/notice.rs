//! Telling the person that a chat is done or needs them, and keeping the computer awake while something works.

use crate::board::{first_line, place};
use crate::chat::{Chat, asked};
use crate::features::{ALL, owner};
use crate::look::*;
use crate::omp::{Ask, Kind, plain};
use crate::phone::Reply;
use crate::{Page, Luma};
use futures::FutureExt as _;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Notices {
    Off,
    /// Only when something waits for an answer.
    Asks,
    #[default]
    All,
}

/// What became of a chat while nobody looked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News {
    Done,
    Failed,
    Asks,
    /// What was set aside is there again.
    Back,
}

impl News {
    pub fn text(self) -> &'static str {
        ["It is done.", "It could not finish.", "It needs your answer.", "Set aside until now."][self as usize]
    }

    pub fn color(self) -> u32 {
        [GOOD, BAD, WAIT, LIGHT][self as usize]
    }
}

/// The notices that are out, by their tag, each with the question it is about if it is about one.
pub type Out = Rc<RefCell<HashMap<String, Option<String>>>>;

/// Characters of a command that a notice shows, and of any other question.
const COMMAND: usize = 120;
const WORDS: usize = 200;
/// Windows shows four lines of text, each of some forty-five characters. The rest it cuts off without a word.
const LINES: usize = 3;
const LINE: usize = 40;

/// The command of a tool call, if that is all there is to it.
fn command<'a>(title: &str, args: &'a Value) -> Option<&'a str> {
    let alone = args.as_object()?.keys().all(|key| matches!(key.as_str(), "command" | "timeout"));
    args["command"].as_str().filter(|_| alone && title.starts_with("bash ")).map(str::trim)
}

/// Whether a notice can show all of a command.
fn shows(command: &str) -> bool {
    let (mut lines, mut at) = (1, 0);
    for word in command.split(' ').map(|w| w.chars().count()) {
        if at > 0 && at + 1 + word > LINE {
            (lines, at) = (lines + 1, 0);
        }
        at += word + usize::from(at > 0);
        // A word longer than a line goes on in the next.
        while at > LINE {
            (lines, at) = (lines + 1, at - LINE);
        }
    }
    // Two dollar signs stand around words that OMP hides.
    let odd = command.is_empty() || command.contains(['\n', '\r', '\t']) || command.contains("$$") || command.contains("  ") || plain(command) != command;
    !odd && command.chars().count() <= COMMAND && lines <= LINES
}

/// What a notice says about a question, and what can be answered from it: the places of "Approve" and "Deny" among the
/// options. Only a command that can be read whole gets them, and it is taken from the call itself, for OMP cuts long
/// questions off.
fn notice_actions(question: &Ask, command: Option<&str>) -> (String, Option<(usize, usize)>) {
    let at = |name: &str| question.options.iter().position(|o| o == name);
    let both = at("Approve").zip(at("Deny")).filter(|_| question.kind == Kind::Approval);
    if let (Some(command), Some(both)) = (command.filter(|c| shows(c)), both) {
        return (command.into(), Some(both));
    }
    let text = plain(question.text.trim());
    (text.char_indices().nth(WORDS).map_or(text.clone(), |(at, _)| format!("{}…", &text[..at])), None)
}

/// Whether Windows or a phone should say it: only what cannot be seen anyway, and only as much as was asked for.
pub fn wanted(news: News, seen: bool, notices: Notices) -> bool {
    !seen && match notices {
        Notices::Off => false,
        Notices::Asks => matches!(news, News::Asks | News::Back),
        Notices::All => true,
    }
}

impl Luma {
    /// The chat is what the person looks at right now.
    pub fn looks_at(&self, chat: &str, window: &Window) -> bool {
        self.parts.quick.shows.as_deref() == Some(chat) || window.is_window_active() && self.current == chat && (self.page == Page::Chat || self.beside())
    }

    /// Something new about a chat. How an agent of a swarm ended is the swarm's business, but its questions are the person's.
    pub fn chat_news(&mut self, id: &str, news: News, window: &Window, cx: &App) {
        if news == News::Done && self.ends_later(id) {
            return;
        }
        let seen = self.looks_at(id, window);
        if let Some(chat) = self.chat_mut(id).filter(|c| c.known.own()) {
            chat.news = (!seen).then_some(news);
            let title = chat.known.title.clone();
            if news != News::Asks {
                self.tell_windows(id, &title, news, seen || self.sees_list(window), cx);
            }
        }
        if news == News::Asks {
            self.tell_asks(window, cx);
        }
    }

    /// Brings the notices about questions up to date: one for each chat or swarm that asks, the oldest question first, and
    /// none for what was answered or seen.
    pub fn tell_asks(&mut self, window: &Window, cx: &App) {
        let mut told = std::mem::take(&mut self.parts.work.told);
        let mut waits: Vec<_> = self.chats.iter().filter(|c| !c.known.hidden).flat_map(|c| c.asks().iter().map(move |ask| (c, ask))).collect();
        waits.sort_by_key(|(_, ask)| ask.at);
        let name = |ask: &Ask| format!("{}/{}", ask.chat, ask.id);
        let all: HashSet<String> = waits.iter().map(|(_, ask)| name(ask)).collect();
        told.retain(|about| all.contains(about));
        let over: Vec<_> = self.parts.work.out.borrow().iter().filter(|(_, about)| about.as_ref().is_some_and(|a| !all.contains(a))).map(|(tag, _)| tag.clone()).collect();
        over.iter().for_each(|tag| self.drop_notice(tag, cx));
        for (chat, ask) in waits {
            let squad = place(&chat.known.swarm).and_then(|(id, _)| self.board.find(id));
            let (tag, title) = squad.map_or_else(|| (chat.known.id.clone(), chat.known.title.clone()), |s| (s.id.clone(), first_line(&s.goal)));
            let (about, out) = (name(ask), self.parts.work.out.borrow().get(&tag).cloned().flatten());
            if self.sees_ask(&chat.known, window) {
                if out.as_ref() == Some(&about) {
                    self.drop_notice(&tag, cx);
                }
                told.insert(about);
            } else if out.is_none() && !self.hushed(&tag) && told.insert(about.clone()) && wanted(News::Asks, false, self.saved.notices) {
                self.show_ask(&tag, &title, chat, ask, cx);
                self.parts.work.out.borrow_mut().insert(tag, Some(about));
            }
        }
        self.parts.work.told = told;
    }

    fn show_ask(&self, tag: &str, title: &str, chat: &Chat, ask: &Ask, cx: &App) {
        let look = ("work:look".to_string(), "Look");
        if !self.parts.work.shows_text() {
            return self.notice(tag, title, News::Asks.text(), vec![look], cx);
        }
        let (body, both) = notice_actions(ask, chat.call_of(ask).and_then(|call| command(&call.title, &call.args)));
        let key = asked(ask)["key"].as_str().unwrap_or_default().to_string();
        let answer = |i: usize| format!("work:{i}|{}|{key}", ask.chat);
        let buttons = both.map(|(yes, no)| [(answer(yes), "Allow"), (answer(no), "Deny")]);
        // The command alone would not say that it still waits for a yes.
        let title = if both.is_some() { format!("Allow this? {title}") } else { title.into() };
        self.notice(tag, &title, &body, buttons.into_iter().flatten().chain([look]).collect(), cx);
    }

    /// A button on a notice about a question. It names the question it was made for, so it answers no other.
    pub fn notice_pressed(&mut self, tag: &str, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        if tag == crate::work::DUE {
            return self.go(crate::work::PAGE, window, cx);
        }
        let mut parts = what.splitn(3, '|');
        let (choice, chat, key) = (parts.next().and_then(|i| i.parse().ok()), parts.next(), parts.next());
        let (Some(choice), Some(chat), Some(key)) = (choice, chat, key) else { return self.notice_clicked(tag, None, window, cx) };
        if self.answer_from_phone(chat, key, &Reply::Choice(choice), cx).is_err() {
            self.say("Answered already.", window, cx);
        }
        self.tell_asks(window, cx);
    }

    pub fn tell_windows(&self, tag: &str, title: &str, news: News, seen: bool, cx: &App) {
        if wanted(news, seen, self.saved.notices) && !self.hushed(tag) {
            self.notice(tag, title, news.text(), vec![], cx);
        }
    }

    /// What is on screen needs no notice any more. A chat that is still being opened does not show how it ended.
    pub fn seen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current.clone();
        if self.looks_at(&id, window) && !self.chat().is_some_and(Chat::loading) {
            self.seen_work(&id, window, cx);
        }
        self.tell_asks(window, cx);
    }

    /// Takes a notice off the screen and out of Windows' list.
    pub fn drop_notice(&self, tag: &str, cx: &App) {
        self.parts.work.out.borrow_mut().remove(tag);
        cx.dismiss_system_notification(tag).detach();
    }

    /// Shows a notice with buttons, each with its id and its words. The id is "feature:what", and `Feature.pressed` hears of it.
    /// Buttons work only while Luma runs.
    pub fn notice(&self, tag: &str, title: &str, body: &str, buttons: Vec<(String, &'static str)>, cx: &App) {
        self.parts.work.out.borrow_mut().insert(tag.into(), None);
        let actions = buttons.into_iter().map(|(id, label)| SystemNotificationAction { id: id.into(), label: label.into() }).collect();
        cx.show_system_notification(SystemNotification { tag: tag.to_string().into(), title: title.to_string().into(), body: body.to_string().into(), actions });
    }

    /// The person clicked a notice, or one of its buttons.
    pub fn notice_clicked(&mut self, tag: &str, button: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((name, what)) = button.and_then(|b| b.split_once(':')) {
            if let Some(press) = ALL.iter().find(|f| f.id == name).and_then(|f| f.pressed) {
                press(self, tag, what, window, cx);
            }
            return cx.notify();
        }
        crate::desk::come_back(window, cx);
        self.parts.work.out.borrow_mut().remove(tag);
        if self.dialog_open {
            // It belongs to the folder and the page it was opened on.
            self.say("Close the dialog first.", window, cx);
        } else {
            self.open_work(tag, window, cx);
        }
        cx.notify();
    }

    /// Opens a chat or a swarm by its ID, as Windows hands it back.
    pub fn open_work(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // One that is not in the list is an agent's whose swarm is gone, or a feature's.
        let known = self.saved.chats.iter().chain(self.chats.iter().map(|c| &c.known)).find(|c| c.id == id).cloned();
        if let Some(feature) = known.as_ref().filter(|k| k.hidden).and_then(|k| ALL.iter().find(|f| f.id == k.origin)) {
            if let Some(show) = feature.shows {
                show(self, id, window, cx);
            } else if feature.page.is_some() {
                self.go(Page::More(feature.id), window, cx);
            }
        } else if let Some(known) = known {
            self.open_anywhere(known, window, cx);
        } else if let Some(project) = self.board.find(id).map(|s| s.project.clone()) {
            let (id, own) = (id.to_string(), project.clone());
            self.in_folder(&project, window, cx, move |this, window, cx| {
                // One that is gone did not open, and the page shows only the swarms of the open one.
                if this.saved.project.as_ref() == Some(&own) {
                    this.show_squad(Some(id.clone()), window, cx);
                }
            });
        } else if let Some(press) = owner(id).and_then(|f| f.pressed) {
            press(self, id, "open", window, cx);
        }
    }

    /// Windows may put the computer to sleep only while nothing works or is about to by itself, and no phone can come in. A
    /// question can wait.
    pub fn stay_awake(&mut self, cx: &App) {
        let works = self.chats.iter().any(|c: &Chat| c.running() && !c.asking()) || self.state.snapshot.runs_summary.active_count > 0;
        let why = reason(works && self.saved.awake, self.saved.awake && self.waits_for_its_time(), self.phone.is_open());
        if why != self.awake.as_ref().map(|(why, _)| *why) {
            match why {
                None => self.awake = None,
                // One that Windows refused is asked for again at the next beat, and the old one stays until then.
                Some(why) => {
                    if let Some(Ok(guard)) = cx.prevent_idle_sleep(why).now_or_never() {
                        self.awake = Some((why, guard));
                    }
                }
            }
        }
    }

    /// Whether something is set to go on by itself soon, at a time that is known. Jobs that only have a time of day are not
    /// counted, or the computer would never sleep again.
    fn waits_for_its_time(&self) -> bool {
        let chats = self.board.wait.chats.iter().filter_map(|w| w.at);
        let swarms = self.board.all.iter().filter_map(|s| s.pause.as_ref()?.next);
        let now = crate::board::now();
        chats.chain(swarms).chain(self.parts.many.go_on_at()).any(|at| soon(at, now)) || self.parts.jobs.held_tonight()
    }
}

/// Buttons of a notice only work while Luma runs, so none may stay when it ends. GPUI does not talk to Windows any more
/// once the program quits, so it is done as the window closes.
pub fn drop_notices_at_the_end(out: Out, window: &Window, cx: &App) {
    let own = window.window_handle().window_id();
    cx.on_window_closed(move |cx, closed| {
        if closed == own {
            out.take().into_keys().for_each(|tag| cx.dismiss_system_notification(&tag).detach());
        }
    })
    .detach();
}

/// Whether the computer stays awake for this time, in milliseconds: from a day before until a moment after, when it is at
/// work. A plan may be back only next week, and one that cannot go on then must not keep the computer awake either.
fn soon(at: u64, now: u64) -> bool {
    now < at + 60_000 && at <= now + 24 * 60 * 60 * 1000
}

/// Why the computer stays awake, if it does. Windows shows it in the list of what keeps it from sleeping.
fn reason(works: bool, waits: bool, phone: bool) -> Option<&'static str> {
    match () {
        _ if phone => Some("Luma can be used from a phone"),
        _ if works => Some("A model is at work in Luma"),
        _ => waits.then_some("Luma waits for a plan that is used up"),
    }
}

#[cfg(test)]
mod tests {
    use super::{News, Notices, command, notice_actions, reason, shows, soon, wanted};
    use crate::form::Form;
    use crate::omp::{Ask, Kind};
    use serde_json::json;
    use std::time::Instant;

    fn ask(kind: Kind, text: &str, options: &[&str]) -> Ask {
        Ask { id: "1".into(), chat: "c".into(), at: Instant::now(), text: text.into(), options: options.iter().map(ToString::to_string).collect(), kind, call: "t".into(), form: Form::default() }
    }

    #[test]
    fn the_computer_stays_awake_for_a_day_at_most() {
        let (now, hour) = (1_000 * 3_600_000, 3_600_000);
        assert!([now - 59_000, now, now + hour, now + 24 * hour].iter().all(|at| soon(*at, now)));
        assert!([0, now - 60_000, now + 24 * hour + 1, now + 7 * 24 * hour].iter().all(|at| !soon(*at, now)));
    }

    #[test]
    fn only_a_command_that_is_seen_whole_can_be_allowed_from_a_notice() {
        let may = ask(Kind::Approval, "Allow tool: bash\nCommand: echo a", &["Approve", "Deny"]);
        assert_eq!(notice_actions(&may, Some("echo a")), ("echo a".into(), Some((0, 1))));
        // The answer for good never comes from a notice, wherever it stands among the others.
        let more = ask(Kind::Approval, "x", &["Approve for this session", "Approve", "Deny"]);
        assert_eq!(notice_actions(&more, Some("echo a")).1, Some((1, 2)));
        for odd in [None, Some(""), Some("echo a\nrm b"), Some("echo $$KEY$$"), Some("echo \u{202E}a"), Some("echo a    ; rm b"), Some(&*"a ".repeat(80))] {
            assert_eq!(notice_actions(&may, odd), (may.text.clone(), None), "{odd:?}");
        }
        assert_eq!(notice_actions(&ask(Kind::YesNo, "Go on?", &["Yes", "No"]), Some("echo a")), ("Go on?".into(), None));
        assert_eq!(notice_actions(&ask(Kind::Approval, &"ä".repeat(500), &["Approve", "Deny"]), None).0.chars().count(), 201);
    }

    #[test]
    fn a_command_has_to_fit_into_a_notice() {
        assert!(shows(&"a".repeat(120)) && !shows(&"a".repeat(121)));
        // Short enough, but each word takes a line of its own.
        assert!(!shows(&["a"; 4].map(|a| a.repeat(28)).join(" ")) && shows(&["a"; 3].map(|a| a.repeat(28)).join(" ")));
    }

    #[test]
    fn a_command_is_known_only_if_nothing_else_belongs_to_it() {
        assert_eq!(command("bash ls", &json!({ "command": "ls", "timeout": 5 })), Some("ls"));
        assert_eq!(command("bash ls", &json!({ "command": "ls", "cwd": "x" })), None);
        assert_eq!(command("write a", &json!({ "command": "ls" })), None);
        assert_eq!(command("bash", &json!(null)), None);
    }

    #[test]
    fn only_what_was_asked_for_is_said() {
        let all = [News::Done, News::Failed, News::Asks];
        assert_eq!(all.map(|n| wanted(n, false, Notices::All)), [true; 3]);
        assert_eq!(all.map(|n| wanted(n, false, Notices::Asks)), [false, false, true]);
        assert_eq!(all.map(|n| wanted(n, false, Notices::Off)), [false; 3]);
        assert_eq!(all.map(|n| wanted(n, true, Notices::All)), [false; 3]);
    }

    #[test]
    fn an_open_door_keeps_it_awake_without_work() {
        assert_eq!(reason(false, false, false), None);
        assert!(reason(true, false, false).unwrap().contains("at work") && reason(false, true, false).unwrap().contains("waits"));
        // While something works, that is the reason, whatever else waits.
        assert_eq!(reason(true, true, false), reason(true, false, false));
        // Work that begins or ends changes nothing for the phone.
        assert!([(false, false), (true, false), (false, true), (true, true)].iter().all(|(works, waits)| reason(*works, *waits, true).unwrap().contains("phone")));
    }
}
