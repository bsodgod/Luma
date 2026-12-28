//! What the helpers of an answer said, under that answer, while they work and after. OMP keeps the words of each in a file
//! beside its own of the chat, and that is read here.

use super::told::{self, Helper, Part, State};
use super::view::{color, part, short, sign, stop_sign};
use super::What;
use crate::chat::mild;
use crate::look::*;
use crate::{Luma, hub, sessions};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

/// With more helpers than this, each shows one line of its words, and else up to three.
const MANY: usize = 6;
/// So much of what one said and did is drawn at once, and sent to a phone.
const DRAWN: usize = 300;
/// How high the words of one that works may get. All of them are in there, and the newest stay in sight.
const HIGH: f32 = 340.;

/// A helper by its chat and its id.
type Who = (String, String);

/// What is known of one from its file.
#[derive(Debug, Default)]
pub(super) struct Talk {
    pub parts: Vec<Part>,
    pub model: String,
    steps: usize,
    end: Option<State>,
    /// How far it was read.
    next: u64,
    asked: bool,
    /// It was read after it ended.
    whole: bool,
    /// What it is saying and thinking right now, until that is in its file.
    pub live: Vec<Part>,
    /// It has said that to the end.
    said: bool,
    /// The words of its latest message in the file, which can be there before OMP tells of the end.
    kept: Vec<Part>,
    scroll: ScrollHandle,
}

#[derive(Default)]
pub(super) struct Crew {
    talks: HashMap<Who, Talk>,
    /// Those that were on screen, here or on a phone.
    wanted: RefCell<HashSet<Who>>,
    /// Which ones the person opened or closed, and whether they worked then. One that works is open by itself, and closes
    /// when it ends.
    folds: HashMap<Who, (bool, bool)>,
    /// Where OMP keeps the files of a chat's helpers.
    folders: HashMap<String, PathBuf>,
}

/// Those that a stored call of the tool `task` started.
pub fn of(result: &Value) -> Vec<String> {
    let mut ids: Vec<String> = vec![];
    for one in ["progress", "results"].iter().flat_map(|key| result["details"][key].as_array().into_iter().flatten()) {
        if let Some(id) = one["id"].as_str().filter(|id| named(id) && !ids.iter().any(|i| i == id)) {
            ids.push(id.into());
        }
    }
    ids
}

/// Whether this can be a file's name and nothing else.
fn named(id: &str) -> bool {
    !id.starts_with('.') && (1..=120).contains(&id.len()) && id.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The messages in a file from this byte on, and where the next ones begin. A line that is not whole yet waits.
fn fresh(file: &Path, from: u64) -> std::io::Result<(Vec<Value>, u64)> {
    let mut file = File::open(file)?;
    let from = if file.metadata()?.len() < from { 0 } else { from };
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    bytes.truncate(bytes.iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1));
    let lines = bytes.split(|b| *b == b'\n').filter(|l| l.starts_with(b"{\"type\":\"message\""));
    let messages = lines.filter_map(|l| serde_json::from_slice::<Value>(l).ok()).map(|mut line| line["message"].take()).collect();
    Ok((messages, from + bytes.len() as u64))
}

impl Talk {
    fn take(&mut self, messages: Vec<Value>, next: u64) {
        if next < self.next {
            (self.parts, self.steps, self.end) = (vec![], 0, None);
        }
        let low = self.low();
        self.next = next;
        if let Some(m) = messages.iter().rfind(|m| m["role"] == "assistant") {
            self.kept = told::so_far(m);
            if self.said || self.kept == self.live {
                (self.live, self.said) = (vec![], false);
            }
        }
        for m in messages.iter().filter(|m| m["role"] == "assistant") {
            if let (Some(provider), Some(model)) = (m["provider"].as_str(), m["model"].as_str()) {
                self.model = format!("{provider}/{model}");
            }
            self.steps += m["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "toolCall").count();
            self.end = match m["stopReason"].as_str() {
                Some("error") => Some(State::Failed),
                Some("aborted") => Some(State::Stopped),
                Some("toolUse") | None => None,
                _ => Some(State::Done),
            };
        }
        told::read(&mut self.parts, &Value::Array(messages));
        self.follow(low);
    }

    /// Takes in what OMP tells while it works. Says whether there is more in its file now.
    fn hear(&mut self, event: &Value) -> bool {
        let own = event["message"]["role"] == "assistant";
        match event["type"].as_str().unwrap_or_default() {
            "message_start" if own => (self.live, self.said, self.kept) = (vec![], false, vec![]),
            "message_update" if own => {
                let low = self.low();
                self.live = told::so_far(&event["message"]);
                self.follow(low);
            }
            "message_end" => {
                if own && told::so_far(&event["message"]) == self.kept {
                    self.live.clear();
                } else {
                    self.said |= own;
                }
                return true;
            }
            "tool_execution_end" | "agent_end" => return true,
            _ => {}
        }
        false
    }

    /// The end of its words is in sight, or nothing is yet.
    fn low(&self) -> bool {
        -self.scroll.offset().y >= self.scroll.max_offset().y - px(30.)
    }

    fn follow(&self, low: bool) {
        if low {
            self.scroll.scroll_to_bottom();
        }
    }

    /// The last thing it said, as plain words.
    fn last(&self) -> String {
        let last = self.parts.iter().chain(&self.live).rev().find_map(|p| match p {
            Part::Said(words) | Part::Wrong(words) => Some(words),
            _ => None,
        });
        last.map_or(String::new(), |words| words.split_whitespace().map(|w| w.replace("**", "").replace('`', "")).filter(|w| !w.is_empty() && !w.chars().all(|c| c == '#')).collect::<Vec<_>>().join(" "))
    }

    /// How it stands, if OMP does not tell of it any more.
    fn line(&self) -> &'static str {
        match self.end {
            Some(state) => state.name(),
            None if self.whole => State::Stopped.name(),
            None => "",
        }
    }
}

impl Luma {
    /// Puts those that just started under the answer that is being written.
    pub(super) fn crew_grows(&mut self, id: &str, cx: &mut Context<Self>) {
        let now: Vec<String> = self.parts.helpers.teams.get(id).into_iter().flat_map(|t| &t.helpers).map(|h| h.id.clone()).filter(|id| named(id)).collect();
        let order = now.clone();
        let Some(chat) = self.chat_mut(id).filter(|c| c.running()) else { return };
        let new: Vec<_> = now.into_iter().filter(|id| !chat.messages.iter().any(|m| m.crew.contains(id))).collect();
        let Some(m) = chat.messages.last_mut().filter(|_| !new.is_empty()) else { return };
        m.crew.extend(new);
        // They start in any order, but show in the one the model gave them.
        m.crew.sort_by_key(|id| order.iter().position(|o| o == id));
        self.remeasure_last(id, cx);
    }

    /// One of them says or does something.
    pub(super) fn crew_hears(&mut self, chat: &str, told: &Value, cx: &mut Context<Self>) {
        let Some(id) = told["id"].as_str().filter(|id| named(id)) else { return };
        let who = (chat.to_string(), id.to_string());
        let more = self.parts.helpers.crew.talks.entry(who.clone()).or_default().hear(&told["event"]);
        if more {
            self.want(&who);
            self.read_crew(cx);
        }
        self.agent_says(chat, id, more, cx);
        self.crew_moved(&HashSet::from([who]), cx);
        cx.notify();
    }

    /// Nothing more is told of what they are saying now.
    pub(super) fn crew_deaf(&mut self, chat: &str) {
        self.parts.helpers.crew.talks.iter_mut().filter(|(who, _)| who.0 == chat).for_each(|(_, t)| t.said = true);
    }

    /// What one of them is saying right now.
    pub fn crew_live(&self, chat: &str, id: &str) -> &[Part] {
        let talk = self.parts.helpers.crew.talks.get(&(chat.to_string(), id.to_string()));
        talk.filter(|_| self.crew_works(chat, id) == Some(true)).map_or(&[], |t| &t.live)
    }

    /// Whether one of them works, if its chat is there to know.
    pub fn crew_works(&self, chat: &str, id: &str) -> Option<bool> {
        self.helper_of(chat, id).map(Helper::works)
    }

    fn helper_of(&self, chat: &str, id: &str) -> Option<&Helper> {
        self.parts.helpers.teams.get(chat)?.helpers.iter().find(|h| h.id == id)
    }

    /// Reads on in the files of those that are looked at, until each has ended.
    pub(super) fn read_crew(&mut self, cx: &mut Context<Self>) {
        let wanted: Vec<_> = self.parts.helpers.crew.wanted.take().into_iter().collect();
        let mut asks = vec![];
        for who in wanted {
            let works = self.helper_of(&who.0, &who.1).is_some_and(Helper::works);
            let crew = &mut self.parts.helpers.crew;
            let (folder, talk) = (crew.folders.get(&who.0).cloned(), crew.talks.entry(who.clone()).or_default());
            if !talk.asked && (works || !talk.whole) {
                talk.asked = true;
                asks.push((who, folder, talk.next, works));
            }
        }
        if asks.is_empty() {
            return;
        }
        let read = cx.background_spawn(async move {
            let mut known: HashMap<String, Option<PathBuf>> = HashMap::new();
            asks.into_iter().map(|(who, folder, next, works)| {
                let folder = known.entry(who.0.clone()).or_insert_with(|| folder.or_else(|| sessions::beside(&hub::agent(), &who.0))).clone();
                let got = folder.as_ref().and_then(|f| fresh(&f.join(format!("{}.jsonl", who.1)), next).ok());
                (who, folder, got, works)
            }).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                let mut moved = HashSet::new();
                for (who, folder, got, works) in read {
                    let crew = &mut this.parts.helpers.crew;
                    if let Some(folder) = folder {
                        crew.folders.insert(who.0.clone(), folder);
                    }
                    let Some(talk) = crew.talks.get_mut(&who) else { continue };
                    (talk.asked, talk.whole) = (false, !works);
                    if let Some((messages, next)) = got {
                        talk.take(messages, next);
                    }
                    moved.insert(who);
                }
                this.crew_moved(&moved, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The answers of these take more or less room now.
    fn crew_moved(&mut self, who: &HashSet<Who>, cx: &mut Context<Self>) {
        let Some(chat) = self.chat() else { return };
        let of = |m: &crate::chat::Message| m.crew.iter().any(|id| who.contains(&(chat.known.id.clone(), id.clone())));
        let at: Vec<_> = chat.messages.iter().enumerate().filter(|(_, m)| of(m)).map(|(i, _)| i).collect();
        for i in at {
            self.scroller.update(cx, |s, cx| s.remeasure_items(i..i + 1, cx));
        }
    }

    /// The person or a phone sees this one, so its words are read.
    fn want(&self, who: &Who) {
        let crew = &self.parts.helpers.crew;
        let ended = !self.helper_of(&who.0, &who.1).is_some_and(Helper::works);
        if !(ended && crew.talks.get(who).is_some_and(|t| t.whole)) {
            crew.wanted.borrow_mut().insert(who.clone());
        }
    }

    /// Forgets those of chats that are gone from memory.
    pub(super) fn crew_goes(&mut self) {
        let here: HashSet<_> = self.chats.iter().map(|c| c.known.id.clone()).collect();
        let crew = &mut self.parts.helpers.crew;
        crew.talks.retain(|(chat, _), _| here.contains(chat));
        crew.folds.retain(|(chat, _), _| here.contains(chat));
        crew.folders.retain(|chat, _| here.contains(chat));
    }

    /// The helpers of an answer, each with its latest words.
    pub(super) fn crew_view(&self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat()?;
        let ids = &chat.messages.get(i).filter(|m| !m.crew.is_empty())?.crew;
        let whose: Vec<Who> = ids.iter().map(|id| (chat.known.id.clone(), id.clone())).collect();
        whose.iter().for_each(|who| self.want(who));
        if whose.iter().any(|who| !self.parts.helpers.crew.talks.contains_key(who)) {
            // Those that were never read do not wait for the next beat.
            cx.spawn(async move |this, cx| { let _ = this.update(cx, |this, cx| this.read_crew(cx)); }).detach();
        }
        let busy = whose.iter().filter(|w| self.helper_of(&w.0, &w.1).is_some_and(Helper::works)).count();
        let count = if ids.len() == 1 { "1 helper".into() } else { format!("{} helpers", ids.len()) };
        let how = if busy > 0 { format!("{busy} at work") } else { "all have ended".into() };
        let head = row().gap_2().child(Icon::empty().path("icons/waypoints.svg").small().text_color(rgb(SOFT))).child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(count)).child(small().child(format!("agents that this chat started, {how}")));
        let lines = if ids.len() > MANY { 1 } else { 3 };
        let few = ids.len() <= MANY;
        let all: Vec<_> = whose.into_iter().map(|who| self.crew_one(i, who, lines, few, cx)).collect();
        Some(col().w_full().mt_3().p_2().gap_1().rounded(px(8.)).border_1().border_color(rgb(LINE)).child(head.px_1()).children(all).into_any_element())
    }

    /// Whether all of its words show. Those of many at once do so only when the person wants it.
    fn unfolded(&self, who: &Who, works: bool, few: bool) -> bool {
        self.parts.helpers.crew.folds.get(who).filter(|f| f.1 == works).map_or(works && few, |f| f.0)
    }

    fn crew_one(&self, i: usize, who: Who, lines: usize, few: bool, cx: &mut Context<Self>) -> AnyElement {
        let crew = &self.parts.helpers.crew;
        let (talk, live) = (crew.talks.get(&who), self.helper_of(&who.0, &who.1));
        let works = live.is_some_and(Helper::works);
        let open = self.unfolded(&who, works, few);
        let name = told::spaced(&who.1);
        let model = talk.map(|t| t.model.as_str()).filter(|m| !m.is_empty()).or(live.map(|h| h.model.as_str())).unwrap_or_default();
        let how = live.map_or_else(|| talk.map_or("", Talk::line).to_string(), Helper::line);
        let failed = how == State::Failed.name();
        let mark = match (live, talk.and_then(|t| t.end)) {
            (Some(h), _) => sign(h),
            (None, Some(State::Done)) => Icon::new(IconName::Check).xsmall().text_color(rgb(GOOD)).into_any_element(),
            (None, Some(State::Failed)) => Icon::new(IconName::Close).xsmall().text_color(rgb(BAD)).into_any_element(),
            _ => dot(DIM).into_any_element(),
        };
        let fold = { let who = who.clone(); cx.listener(move |this, _, _, cx| {
            this.parts.helpers.crew.folds.insert(who.clone(), (!open, works));
            this.scroller.update(cx, |s, cx| s.remeasure_items(i..i + 1, cx));
            cx.notify();
        }) };
        let paid = self.state.snapshot.mark(model);
        let line = keyed(row().id(SharedString::from(format!("crew-{}", who.1))))
            .test_support()
            .aria_label(format!("{name}: {how}"))
            .flex_1()
            .min_w_0()
            .h(px(26.))
            .px_1()
            .gap_2()
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(HOVER)))
            .child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }).xsmall().text_color(rgb(DIM)))
            .child(row().flex_none().w(px(14.)).justify_center().child(mark))
            .child(div().flex_none().max_w(px(220.)).truncate().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(live.map_or_else(|| if model.is_empty() { TEXT } else { maker(model) }, color))).child(name.clone()))
            .child(small().flex_1().min_w_0().truncate().when(failed, |d| d.text_color(rgb(BAD))).child(how))
            .children((!model.is_empty()).then(|| small().flex_none().max_w(px(150.)).truncate().child(format!("{}{paid}", short(model)))))
            .children(live.map(|h| small().flex_none().child(h.took())))
            .on_click(fold);
        let stop = live.filter(|h| h.works()).map(|h| {
            let what = What::Helper(h.clone());
            stop_sign(format!("crew-stop-{}", who.1), format!("Stop {name}")).on_click(cx.listener(move |this, _, window, cx| this.stop_what(&what, window, cx)))
        });
        let head = row().w_full().child(line).children(stop);
        let last = talk.map(Talk::last).unwrap_or_default();
        let body = if open { Some(self.crew_words(&who, talk, live, works, cx)) } else { (!last.is_empty()).then(|| div().w_full().pl(px(42.)).pr_2().pb_1().child(div().w_full().text_size(px(12.5)).text_color(rgb(SOFT)).line_clamp(lines).text_ellipsis().child(last)).into_any_element()) };
        col().w_full().child(head).children(body).into_any_element()
    }

    /// All that one said and did.
    fn crew_words(&self, who: &Who, talk: Option<&Talk>, live: Option<&Helper>, works: bool, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let open = move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.open_link(url, window, cx));
        };
        let parts = talk.map(|t| t.parts.as_slice()).unwrap_or_default();
        let (from, strict) = (parts.len().saturating_sub(DRAWN), self.strict(&who.0));
        let live_now = talk.filter(|_| works).map(|t| t.live.as_slice()).unwrap_or_default();
        let all = parts.iter().chain(live_now).enumerate().skip(from).map(|(at, p)| part(&format!("{}-{}", who.0, who.1), at, p, strict, open.clone())).collect::<Vec<_>>();
        let none = (parts.is_empty() && live_now.is_empty()).then(|| small().child(if works { "It has not said anything yet." } else { "OMP kept nothing of what it said." }));
        let near = live.filter(|_| works).map(|h| {
            let what = What::Helper(h.clone());
            row().child(button("crew-near", "Tell it something").outline().on_click(cx.listener(move |this, _, window, cx| this.open_look(what.clone(), window, cx))))
        });
        let task = live.map(|h| h.task.clone()).filter(|t| !t.is_empty()).map(|t| small().child(format!("Its task: {t}")));
        let words = col().w_full().gap_2().children((from > 0).then(|| small().child(format!("{from} earlier words and steps are left out.")))).children(none).children(all);
        // While it works, its words grow in a box of their own, so that the chat stays readable.
        let words = match talk.filter(|_| works) {
            Some(talk) => div().id(SharedString::from(format!("crew-words-{}", who.1))).w_full().max_h(px(HIGH.min(Room::now().high * 0.45))).overflow_y_scroll().track_scroll(&talk.scroll).child(words).into_any_element(),
            None => words.into_any_element(),
        };
        col().w_full().pl(px(42.)).pr_2().pb_2().gap_2().text_size(px(13.)).children(task).child(words).children(near).into_any_element()
    }

    /// The helpers of an answer, for a phone.
    pub fn crew_told(&self, chat: &str, ids: &[String]) -> Vec<Value> {
        let one = |id: &String| {
            let who = (chat.to_string(), id.clone());
            self.want(&who);
            let (talk, live) = (self.parts.helpers.crew.talks.get(&who), self.helper_of(chat, id));
            let model = talk.map(|t| t.model.as_str()).filter(|m| !m.is_empty()).or(live.map(|h| h.model.as_str())).unwrap_or_default();
            let last: String = mild(&talk.map(Talk::last).unwrap_or_default()).chars().take(240).collect();
            let color = if model.is_empty() { DIM } else { maker(model) };
            json!({ "id": id, "name": mild(&told::spaced(id)), "model": short(model), "color": format!("#{color:06x}"), "how": mild(&live.map_or_else(|| talk.map_or("", Talk::line).to_string(), Helper::line)), "works": live.is_some_and(Helper::works), "last": last })
        };
        ids.iter().map(one).collect()
    }

    /// All that one said and did, for a phone. Nothing, if it was not read yet.
    pub(super) fn crew_said(&self, chat: &str, id: &str) -> Value {
        let who = (chat.to_string(), id.to_string());
        self.want(&who);
        let talk = self.parts.helpers.crew.talks.get(&who);
        let part = |p: &Part| match p {
            Part::Told(words) => json!({ "kind": "told", "text": mild(words) }),
            Part::Said(words) => json!({ "kind": "said", "text": mild(words) }),
            Part::Thought(words) => json!({ "kind": "thought", "text": mild(words) }),
            Part::Wrong(words) => json!({ "kind": "wrong", "text": mild(words) }),
            Part::Step(_, title, how) => json!({ "kind": "step", "text": mild(title), "ok": how }),
        };
        let parts = talk.map(|t| t.parts.as_slice()).unwrap_or_default();
        let works = self.helper_of(chat, id).is_some_and(Helper::works);
        json!({ "parts": parts.iter().skip(parts.len().saturating_sub(DRAWN)).chain(talk.into_iter().flat_map(|t| &t.live)).map(part).collect::<Vec<_>>(), "works": works, "read": talk.is_some_and(|t| t.whole || t.next > 0), "stops": works })
    }
}

#[cfg(test)]
mod tests {
    use super::{Talk, fresh, named, of};
    use crate::helpers::told::{Part, State};
    use serde_json::json;

    #[test]
    fn a_stored_call_names_its_helpers() {
        let running = json!({ "details": { "results": [], "progress": [{ "id": "ReadNotes" }, { "id": "FindThings-2" }] } });
        assert_eq!(of(&running), ["ReadNotes", "FindThings-2"]);
        // One that is done stands in both, and what is no name of a file is left out.
        let done = json!({ "details": { "results": [{ "id": "A" }, { "id": "../x" }, { "id": "C:\\x" }], "progress": [{ "id": "A" }] } });
        assert_eq!(of(&done), ["A"]);
        assert!(of(&json!({})).is_empty() && !named("") && !named(".x") && named("Fix_auth.2"));
    }

    #[test]
    fn a_file_is_read_on_as_it_grows() {
        let dir = std::env::temp_dir().join(format!("luma-crew-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("A.jsonl");
        let line = |m: serde_json::Value| format!("{{\"type\":\"message\",\"id\":\"1\",\"message\":{m}}}\n");
        let first = "{\"type\":\"session\"}\n".to_string() + &line(json!({ "role": "assistant", "provider": "mock", "model": "one", "stopReason": "toolUse", "content": [{ "type": "text", "text": "I **look** at `a.md`." }, { "type": "toolCall", "id": "t", "name": "read", "arguments": { "path": "a.md" } }] }));
        let last = line(json!({ "role": "assistant", "provider": "mock", "model": "one", "stopReason": "stop", "content": [{ "type": "text", "text": "Done." }] }));
        let mut talk = Talk::default();
        std::fs::write(&file, first.clone() + &last[..20]).unwrap();
        let (messages, next) = fresh(&file, 0).unwrap();
        talk.take(messages, next);
        assert_eq!((next, talk.last().as_str(), talk.model.as_str(), talk.end, talk.steps), (first.len() as u64, "I look at a.md.", "mock/one", None, 1));
        std::fs::write(&file, first.clone() + &last).unwrap();
        let (messages, next) = fresh(&file, next).unwrap();
        talk.take(messages, next);
        assert_eq!((talk.last().as_str(), talk.end, talk.line(), talk.parts.len()), ("Done.", Some(State::Done), "Done", 3));
        // What it is saying shows until it is in the file.
        let says = |kind: &str, text: &str| json!({ "type": kind, "message": { "role": "assistant", "content": [{ "type": "thinking", "thinking": "Hm." }, { "type": "text", "text": text }] } });
        assert!(!talk.hear(&says("message_start", "")) && !talk.hear(&says("message_update", "One mo")));
        assert_eq!(talk.live, [Part::Thought("Hm.".into()), Part::Said("One mo".into())]);
        talk.take(vec![json!({ "role": "toolResult" })], next);
        assert!(talk.last() == "One mo" && talk.hear(&says("message_end", "One more.")) && talk.live.len() == 2);
        talk.take(vec![says("", "One more.")["message"].clone()], next);
        assert!(talk.live.is_empty() && talk.parts.ends_with(&[Part::Thought("Hm.".into()), Part::Said("One more.".into())]));
        // The file can have it before OMP tells of its end.
        talk.hear(&says("message_start", ""));
        talk.hear(&says("message_update", "Las"));
        talk.take(vec![says("", "Last.")["message"].clone()], next);
        assert!(talk.hear(&says("message_end", "Last.")) && talk.live.is_empty() && !talk.said);
        // OMP wrote it anew, and it is shorter.
        std::fs::write(&file, &last).unwrap();
        let (messages, next) = fresh(&file, next).unwrap();
        talk.take(messages, next);
        assert_eq!(talk.parts, [Part::Said("Done.".into())]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
