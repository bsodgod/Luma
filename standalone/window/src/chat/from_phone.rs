//! What a phone may do with chats besides writing in one. Whatever it names is looked up here, and nothing it does moves
//! the page, the box or the dialogs of the window.

use super::fill::fill_wish;
use super::told::{NOT_LISTED, OPENING, SWARM, color, command, folder_id, mild, waiting_key};
use super::start::Start;
use super::{Chat, End, GONE, Tool, ToolState, Words};
use crate::{Luma, folders};
use crate::look::folder;
use crate::omp::{Effort, Mode};
use crate::steps::quoted;
use crate::phone::{Back, NOT_ALL, UNKNOWN};
use gpui_kit::{AppContext as _, Context, Image, ImageFormat, Window};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::Arc;

const SHORTENING: &str = "Room is being made in this chat. Try again in a moment.";
pub(super) const APART: &str = "The chat went back. Send a message first, then try again.";
pub(super) const NO_OMP: &str = "OMP does not run for this chat now. Send a message first, then try again.";
const LATE: &str = "This is not the last answer any more.";

/// One of a fixed list of choices, by its name. Nothing means the usual one.
fn choice<T: DeserializeOwned>(value: &Value, usual: T) -> Result<T, String> {
    match value {
        Value::Null => Ok(usual),
        name if name == "" => Ok(usual),
        name => serde_json::from_value(name.clone()).map_err(|_| UNKNOWN.into()),
    }
}

/// A name the way the list takes it.
fn title(text: &str) -> String {
    let words: Vec<_> = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(60).collect()
}

/// The folder has to be there before OMP can start in it.
fn still_there(project: &str) -> Result<(), String> {
    if folders::look(project) == folders::Is::There { Ok(()) } else { Err(format!("The folder {} is not there any more.", folder(project))) }
}

/// Whether a browser can show pictures of this kind.
fn seen(format: ImageFormat) -> bool {
    matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Webp | ImageFormat::Gif | ImageFormat::Bmp)
}

impl Chat {
    /// Whether a phone can send this waiting message now. A command was meant for the PC, and stays there.
    pub(super) fn may_go(&self, words: &Words) -> bool {
        !command(&words.text) && (self.takes(words) || !self.running() && !self.shortening)
    }
}

impl Luma {
    /// Begins a chat and sends its first message. Gives its name.
    pub fn new_from_phone(&mut self, with: &Value, pictures: Vec<Arc<Image>>, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        let text = with["text"].as_str().unwrap_or_default().trim();
        self.unfit(text, pictures.len())?;
        let project = with["folder"].as_str().and_then(|id| self.known_folders().into_iter().find(|p| folder_id(p) == id));
        let project = project.ok_or("Luma does not know this folder any more. Pick another one.")?.to_string();
        let (mode, effort) = (choice(&with["mode"], Mode::default())?, choice(&with["effort"], self.saved.effort)?);
        self.may_give(mode)?;
        let model = with["model"].as_str().filter(|m| !m.is_empty());
        let start = Start { folder: project, model: model.map(Into::into), mode, effort, fast: with["fast"] == true, text: text.into(), pictures, plans: with["plans"] == true, ..Default::default() };
        self.start_chat(start, window, cx).map_err(|why| mild(&why))
    }

    pub fn chat_from_phone(&mut self, what: &str, id: &str, with: &Value, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        let word = |key: &str| with[key].as_str().unwrap_or_default();
        let (at, key) = (place(&with["at"]), word("key"));
        match what {
            "steps" => back.give(self.steps_for_phone(id, at)),
            "files" => back.give(self.files_for_phone(id, at, key)),
            "diff" => self.diff_for_phone(id, at, key, word("path"), back, cx),
            "undo" => self.undo_from_phone(id, at, key, with["again"] == true, back, cx),
            "picture" => self.picture_for_phone(id, at, place(&with["n"]), back, cx),
            "find" => self.find_for_phone(word("query"), word("folder"), back, cx),
            "models" => back.give(Ok(self.models_for_phone())),
            _ => back.done(self.change_from_phone(what, id, with, window, cx).map_err(|why| mild(&why))),
        }
    }

    fn change_from_phone(&mut self, what: &str, id: &str, with: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let word = |key: &str| with[key].as_str().unwrap_or_default();
        let (at, text) = (place(&with["at"]), word("text").trim());
        match what {
            "model" => {
                if self.in_swarm(self.shown_chat(id)?) {
                    return Err(SWARM.into());
                }
                self.has_model(word("model"))?;
                self.set_model(id, word("model").into());
                self.note(id, window, cx);
                self.sync_picker_of(id, window, cx);
            }
            "effort" => {
                let effort = choice(&with["effort"], None::<Effort>)?.ok_or(UNKNOWN)?;
                let chat = self.shown_chat(id)?;
                if self.in_swarm(chat) {
                    return Err(SWARM.into());
                }
                if !self.efforts(chat).contains(&effort) {
                    return Err("The model of this chat has no such choice.".into());
                }
                self.set_effort(id, effort, window, cx);
            }
            "list" => self.list_act(id, super::list::Act::named(word("act")).ok_or(UNKNOWN)?, window, cx)?,
            "fast" => self.set_fast(id, with["on"].as_bool().ok_or(UNKNOWN)?, window, cx)?,
            "mode" => {
                let mode = choice(&with["mode"], None::<Mode>)?.ok_or(UNKNOWN)?;
                let chat = self.shown_chat(id)?;
                if chat.known.mode != mode {
                    self.at_rest(chat)?;
                    self.may_give(mode)?;
                    self.choose_mode(id, mode, window, cx);
                }
            }
            "name" => {
                self.listed_chat(id)?;
                let title = title(word("title"));
                if title.is_empty() {
                    return Err("Write a name first.".into());
                }
                self.alter(id, |k| k.title = title.clone(), window, cx);
            }
            "pin" => {
                self.listed_chat(id)?;
                self.pin_chat(id, with["on"].as_bool().ok_or(UNKNOWN)?, window, cx);
            }
            "remove" => self.remove_from_phone(id, window, cx)?,
            "again" => {
                let chat = self.shown_chat(id)?;
                self.at_rest(chat)?;
                let last = chat.messages.last().filter(|m| at + 1 == chat.messages.len() && m.repeats()).ok_or(LATE)?;
                if self.commands(&last.prompt) {
                    return Err("This was a command, and those only work on the PC.".into());
                }
                let model = with["model"].as_str().filter(|m| !m.is_empty());
                match model {
                    Some(model) => self.has_model(model)?,
                    None => drop(self.model_of(Some(chat)).ok_or(self.no_model_here())?),
                }
                self.can_answer(chat)?;
                if !self.retry(id, model.map(Into::into), window, cx)? {
                    return Err(LATE.into());
                }
                self.sync_picker_of(id, window, cx);
            }
            "wait" => {
                let chat = self.shown_chat(id)?;
                self.at_rest(chat)?;
                let failed = chat.messages.last().filter(|m| at + 1 == chat.messages.len() && m.end == End::Failed).ok_or(LATE)?;
                if self.commands(&failed.prompt) {
                    return Err("This was a command, and those only work on the PC.".into());
                }
                self.wait_for_plan(id, with["on"] == true, cx)?;
            }
            "go_on" => {
                let chat = self.shown_chat(id)?;
                self.at_rest(chat)?;
                chat.messages.last().filter(|m| at + 1 == chat.messages.len() && matches!(m.end, End::Stopped | End::CutOff) && !m.repeats()).ok_or(LATE)?;
                self.can_answer(chat)?;
                self.go_on_with(id, window, cx)?;
            }
            "explain" => {
                let chat = self.shown_chat(id)?;
                self.at_rest(chat)?;
                self.can_answer(chat)?;
                self.explain_from_phone(id, at, word("key"), window, cx)?;
            }
            "clear" => {
                self.fill_ready(id)?;
                self.fill_clear(id, true, window, cx);
            }
            "shorten" => {
                let wish = fill_wish(text)?;
                self.fill_ready(id)?;
                self.fill_shorten(id, &wish, true, window, cx);
            }
            "aside" => {
                if let Some(why) = self.no_side(self.shown_chat(id)?) {
                    return Err(why.into());
                }
                self.unfit(text, 0)?;
                if command(text) {
                    return Err("A side question cannot use a skill. Send it as a message.".into());
                }
                self.put_aside(id, text.into(), window, cx)?;
            }
            "aside_close" => {
                self.shown_chat(id)?;
                self.close_aside(id, window, cx);
            }
            _ => return self.queue_from_phone(what, id, word("key"), text, window, cx),
        }
        cx.notify();
        Ok(())
    }

    /// What a phone does with messages that wait. Those have to be the ones it showed, for they go away by themselves.
    fn queue_from_phone(&mut self, what: &str, id: &str, key: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let chat = self.shown_chat(id)?;
        let next = &chat.next;
        let meant = || next.waiting.iter().position(|w| !key.is_empty() && waiting_key(w) == key).ok_or("This message does not wait any more.".to_string());
        match what {
            "next_drop" => {
                let at = meant()?;
                self.chat_mut(id).ok_or(GONE)?.next.drop_at(at);
            }
            "next_undrop" => {
                next.dropped.as_ref().filter(|(_, words)| waiting_key(words) == key).ok_or("This message cannot be had back any more.")?;
                let runs = chat.running() || chat.shortening;
                self.chat_mut(id).ok_or(GONE)?.next.undrop(runs);
            }
            "next_edit" => {
                let at = meant()?;
                self.unfit(text, next.waiting[at].pictures.len())?;
                let mut words = Words { text: text.into(), ida: None, ..next.waiting[at].clone() };
                self.goto_pin(id, &mut words, cx)?;
                self.chat_mut(id).ok_or(GONE)?.next.waiting[at] = words;
            }
            "next_now" => {
                let at = meant()?;
                self.may_send(chat, at)?;
                self.send_now(id, at, true, window, cx)?;
            }
            "next_go_on" => {
                if !next.paused || next.waiting.is_empty() {
                    return Err("No message is on hold.".into());
                }
                self.may_send(chat, 0)?;
                self.chat_mut(id).ok_or(GONE)?.next.paused = false;
                self.send_now(id, 0, true, window, cx)?;
            }
            "next_back" => {
                if next.on_way().next().is_none() {
                    return Err("The model has it already.".into());
                }
                self.take_back(id, cx);
            }
            _ => return Err(UNKNOWN.into()),
        }
        cx.notify();
        Ok(())
    }

    /// Whether this waiting message can go out now.
    fn may_send(&self, chat: &Chat, at: usize) -> Result<(), String> {
        if self.in_swarm(chat) {
            return Err(SWARM.into());
        }
        if self.commands(&chat.next.waiting[at].text) {
            return Err("What starts with / is a command, and those only work on the PC.".into());
        }
        if !chat.may_go(&chat.next.waiting[at]) {
            return Err("It cannot go in right now. It waits for the end of this.".into());
        }
        self.can_answer(chat)
    }

    /// The chat stays in OMP and in the history. What the person began to write in it here would be lost.
    fn remove_from_phone(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.listed_chat(id)?;
        let here = self.current == id;
        if let Some(chat) = self.chats.iter().find(|c| c.known.id == id) {
            if chat.running() || chat.shortening {
                return Err("The chat is still at work. Stop it first.".into());
            }
            if chat.unsent() {
                return Err("Messages still wait in this chat. Send or remove them first.".into());
            }
            if self.wrote(chat, cx) {
                return Err("Somebody began to write in this chat on the PC. Send or clear that there first.".into());
            }
        }
        let focus = window.focused(cx);
        self.remove_chat(id, window, cx);
        // A new chat takes its place here, and with it the box takes the keys. They belong to where the person was.
        if let Some(focus) = focus.filter(|_| here) {
            window.focus(&focus, cx);
        }
        Ok(())
    }

    /// A chat that is open here, as it is when a phone shows it.
    pub(super) fn shown_chat(&self, id: &str) -> Result<&Chat, String> {
        self.chats.iter().find(|c| c.known.id == id).ok_or("The PC has put this chat away. Open it again from the list.".into())
    }

    /// Only a chat of the list has a name and a place of its own.
    fn listed_chat(&self, id: &str) -> Result<(), String> {
        match () {
            _ if self.saved.chats.iter().any(|c| c.id == id) => Ok(()),
            _ if self.chats.iter().any(|c| c.known.id == id && !c.known.swarm.is_empty()) => Err("This chat belongs to a swarm and stays as it is there.".into()),
            _ => Err(NOT_LISTED.into()),
        }
    }

    /// Nothing goes on in the chat, so it can take something new.
    pub(super) fn at_rest(&self, chat: &Chat) -> Result<(), String> {
        match () {
            _ if self.in_swarm(chat) => Err(SWARM.into()),
            _ if chat.loading => Err(OPENING.into()),
            _ if chat.running() => Err("The chat is still answering. Wait for the end or stop it.".into()),
            _ if chat.shortening => Err(SHORTENING.into()),
            _ => Ok(()),
        }
    }

    /// Whether there is a model for the next message, and a folder for OMP to start in.
    pub(super) fn can_answer(&self, chat: &Chat) -> Result<(), String> {
        self.model_of(Some(chat)).ok_or(self.no_model_here())?;
        if chat.link.is_some() { Ok(()) } else { still_there(&chat.known.project) }
    }

    /// Why no question on the side can be asked now.
    pub(super) fn no_side(&self, chat: &Chat) -> Option<&'static str> {
        match () {
            _ if self.in_swarm(chat) => Some(SWARM),
            _ if chat.loading => Some(OPENING),
            _ if chat.shortening => Some(SHORTENING),
            _ if chat.messages.is_empty() => Some("Ask the first question in the chat itself."),
            _ if chat.link.is_none() => Some(NO_OMP),
            _ if self.model_of(Some(chat)).is_none() => Some(self.no_model_here()),
            _ if chat.apart() => Some(APART),
            _ if chat.aside.as_ref().is_some_and(|a| a.busy) => Some("The last question still waits for its answer."),
            _ => None,
        }
    }

    fn has_model(&self, model: &str) -> Result<(), String> {
        if self.state.snapshot.choices().iter().any(|m| m == model) { Ok(()) } else { Err("This model is not there any more. Pick another one.".into()) }
    }

    /// Full access runs any command unasked, so the person has to allow it at the PC first.
    fn may_give(&self, mode: Mode) -> Result<(), String> {
        if mode == Mode::Full && !self.phone_gives_all() { Err(NOT_ALL.into()) } else { Ok(()) }
    }

    fn sync_picker_of(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.current == id {
            self.sync_picker(window, cx);
        }
    }

    fn steps_for_phone(&self, id: &str, at: usize) -> Result<Value, String> {
        let m = self.shown_chat(id)?.messages.get(at).ok_or("This message is not in the chat any more.")?;
        let state = |state| match state {
            ToolState::Running => "running",
            ToolState::Done => "done",
            ToolState::Failed => "failed",
        };
        // What the model says of a step goes first, and what it really was below that.
        let step = |t: &Tool| {
            let (title, raw) = if t.says.is_empty() { (t.whole(), None) } else { (quoted(&t.says), Some(mild(&t.whole()))) };
            json!({ "title": mild(&title), "raw": raw, "state": state(t.state), "said": mild(&t.said) })
        };
        Ok(json!({ "steps": m.tools.iter().map(step).collect::<Vec<_>>() }))
    }

    fn picture_for_phone(&self, id: &str, at: usize, n: usize, back: Back, cx: &mut Context<Self>) {
        let picture = self.shown_chat(id).and_then(|c| c.messages.get(at).and_then(|m| m.pictures.get(n)).cloned().ok_or("This picture is not in the chat any more.".into()));
        match picture {
            Ok(picture) if seen(picture.format) => cx.background_spawn(async move { back.give(Ok(json!({ "data": format!("data:{};base64,{}", picture.format.mime_type(), crate::link::encode(&picture.bytes)) }))) }).detach(),
            Ok(_) => back.no("A browser cannot show this kind of picture."),
            Err(why) => back.no(why),
        }
    }

    /// Every model of every account, the way the list here has them.
    fn models_for_phone(&self) -> Value {
        let snapshot = &self.state.snapshot;
        let groups = snapshot.accounts().into_iter().map(|a| {
            let model = |m: &crate::hub::Model| {
                let id = format!("{}/{}", a.provider, m.id);
                let title = m.name.as_deref().filter(|name| *name != m.id).unwrap_or_default();
                json!({ "id": id, "name": m.id, "title": title, "color": color(&id), "sees": m.input.iter().any(|i| i == "image"), "thinks": m.reasoning, "cyber": crate::cyber::access(&id), "fast": Self::fast_new(&id) })
            };
            // The name comes with how many models there are, and a phone counts by itself.
            let name = a.label.rsplit_once(" (").map_or(a.label.as_str(), |l| l.0);
            json!({ "name": name, "paid": snapshot.may_cost(&a.provider), "models": snapshot.models(&a.provider, &a.profile).iter().map(model).collect::<Vec<_>>() })
        });
        json!({ "groups": groups.collect::<Vec<_>>() })
    }
}

/// A place in a list. What is none is past the end of all of them.
fn place(value: &Value) -> usize {
    value.as_u64().and_then(|n| u32::try_from(n).ok()).map_or(u32::MAX as usize, |n| n as usize)
}

#[cfg(test)]
mod tests {
    use super::{choice, place, still_there, title};
    use crate::chat::pictures::Words;
    use crate::chat::{Chat, PENDING};
    use crate::omp::{Effort, Mode};
    use serde_json::{Value, json};

    #[test]
    fn a_choice_has_to_be_one_of_the_list() {
        assert_eq!(choice(&json!("full"), Mode::Ask), Ok(Mode::Full));
        assert_eq!([choice(&Value::Null, Effort::Quick), choice(&json!(""), Effort::Quick), choice(&json!("most"), Effort::Quick)], [Ok(Effort::Quick), Ok(Effort::Quick), Ok(Effort::Most)]);
        for odd in [json!("Full"), json!("yolo"), json!(2), json!({ "full": 1 }), json!(["full"])] {
            assert!(choice(&odd, Mode::Ask).is_err(), "{odd}");
        }
    }

    #[test]
    fn a_name_is_one_short_line() {
        assert_eq!(title("  a\n\tb \u{0} c "), "a b c");
        assert_eq!((title(" \n ").as_str(), title(&"ü".repeat(99)).chars().count()), ("", 60));
    }

    #[test]
    fn a_place_that_is_none_is_past_every_end() {
        assert_eq!(place(&json!(3)), 3);
        for odd in [json!(-1), json!("3"), json!(1.5), json!(u64::MAX), Value::Null] {
            assert!(place(&odd) + 1 > 1 << 30, "{odd}");
        }
    }

    #[test]
    fn a_folder_that_is_gone_is_named_without_its_path() {
        let why = still_there(r"C:\Users\somebody\no such folder").unwrap_err();
        assert!(why.contains("no such folder") && !why.contains("somebody"));
    }

    #[test]
    fn a_waiting_message_goes_when_it_can_and_a_command_never() {
        let words = |text: &str| Words { text: text.into(), ..Default::default() };
        let mut chat = Chat::default();
        assert!(chat.may_go(&words("a")) && !chat.may_go(&words("/exit")));
        chat.shortening = true;
        assert!(!chat.may_go(&words("a")));
        (chat.shortening, chat.prompt) = (false, Some(format!("{PENDING}0")));
        assert!(!chat.may_go(&words("a")));
    }
}
