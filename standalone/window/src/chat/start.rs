//! Chats that a part of Luma starts, not the person at the message box. The page and the open folder stay as they are.

use super::again::{Place, meaning, refusal};
use super::pictures::Words;
use super::{Chat, End, GONE, Message, history, way};
use crate::Luma;
use crate::folders;
use crate::look::folder;
use crate::omp::{Ask, Effort, Mode};
use crate::saved::Known;
use gpui_kit::*;
use serde_json::{Value, json};
use std::sync::Arc;

/// What a new chat gets.
#[derive(Default)]
pub struct Start {
    pub folder: String,
    /// As "provider/model"; the one new chats start with if there is none.
    pub model: Option<String>,
    pub mode: Mode,
    pub effort: Effort,
    /// Its model answers faster and dearer.
    pub fast: bool,
    pub text: String,
    pub pictures: Vec<Arc<Image>>,
    /// Its name in the list. Without one it is named by its text.
    pub title: String,
    /// The id of the feature that starts it, or "" for the person's own wish.
    pub origin: &'static str,
    /// The person wrote the text, although a feature starts the chat.
    pub theirs: bool,
    /// It stays out of the lists and gives no notices. The feature shows it, and takes it away with `drop_chat`.
    pub hidden: bool,
    /// It begins with all that was said in another chat.
    pub from: Option<Source>,
    /// Luma's own small helper: it gets nothing that was added.
    pub bare: bool,
    /// See `Known::unpaid`.
    pub unpaid: bool,
    /// It shows a plan first.
    pub plans: bool,
}

/// A chat that another one begins as a copy of. It stays as it is.
#[derive(Clone)]
pub struct Source {
    pub chat: String,
    /// The copy goes back to before this message.
    pub before: Option<Place>,
}

/// Which of these messages a place means.
pub(super) fn at_place(all: &[Message], place: &Place) -> Option<usize> {
    match place {
        Place::Said(prompt, after) => all.iter().enumerate().filter(|(_, m)| m.prompt == *prompt).rev().nth(*after).map(|(i, _)| i),
        Place::Entry(entry) => all.iter().position(|m| m.entry == *entry),
    }
}

/// Where OMP has to go back to in what it `said` it has of the chat. None if it is there already, or at the start of a chat
/// without anything in it.
fn place_in(said: &Value, back: &Place) -> Result<Option<String>, String> {
    let still = |why: &str| Err(format!("{why} If you try again, the model still gets what you left out."));
    if said["success"] != true {
        let why = said["error"].as_str().unwrap_or("OMP did not say why.");
        return still(&if super::too_large(said) { "The chat is too large to go back in it.".into() } else { format!("The chat could not go back. {why}") });
    }
    let known = said["data"]["entries"].as_array().map(|e| history(&way(e, &said["data"]["leafId"]))).unwrap_or_default();
    match back {
        _ if known.is_empty() => Ok(None),
        Place::Said(..) => match at_place(&known, back) {
            Some(i) => Ok(Some(known[i].entry.clone())),
            None => still("OMP cannot find the message to go back to."),
        },
        // If it is gone, the last try got as far as that.
        Place::Entry(entry) => Ok(at_place(&known, back).map(|_| entry.clone())),
    }
}

impl Message {
    pub fn pictures(&self) -> &[Arc<Image>] {
        &self.pictures
    }

    /// Why there is no whole answer. It names no model, as what a service says about a failure can do.
    pub fn trouble(&self) -> &'static str {
        match self.end {
            End::Failed => meaning(self.code, self.error.as_deref().unwrap_or_default()),
            // A copy had nothing to begin with.
            End::CutOff if self.error.as_ref().is_some_and(|e| e.starts_with("Error: Session ") && e.contains("not found")) => "OMP does not have this chat any more, so there was nothing to copy.",
            End::CutOff => "OMP ended before this was finished.",
            _ => "",
        }
    }
}

/// Whether nobody opens this chat again once its feature lets go of it. The rows of a list and the runs of jobs still lead
/// to theirs, and in the one on screen the person may write on.
fn helper(known: &Known, current: &str) -> bool {
    known.hidden && known.swarm.is_empty() && !["many", "jobs"].contains(&&*known.origin) && known.id != current
}

impl Luma {
    /// Starts a chat and gives its id. How it goes comes as `Event`s.
    pub fn start_chat(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        if folders::look(&start.folder) != folders::Is::There {
            return Err(format!("The folder {} is not there any more.", folder(&start.folder)));
        }
        match &start.model {
            Some(model) if !self.state.snapshot.choices().contains(model) => return Err(self.apikeys_why(model).unwrap_or("This model is not there any more. Pick another one.".into())),
            None if self.model_of(None).is_none() => return Err(self.apikeys_none().into()),
            _ => {}
        }
        if start.from.as_ref().is_some_and(|s| self.chats.iter().any(|c| c.known.id == s.chat && c.running())) {
            return Err("Wait until this chat has its answer.".into());
        }
        let mut chat = Chat::new(&start.folder, start.effort);
        chat.source = start.from;
        let known = &mut chat.known;
        (known.mode, known.title, known.origin, known.hidden) = (start.mode, start.title, start.origin.into(), start.hidden);
        (known.bare, known.unpaid, known.plans) = (start.bare, start.unpaid, start.plans);
        let id = known.id.clone();
        self.keep(chat);
        if let Some(model) = start.model {
            self.set_model(&id, model);
        }
        if start.fast && let Err(why) = self.set_fast(&id, true, window, cx) {
            self.chats.retain(|c| c.known.id != id);
            return Err(why);
        }
        let foreign = !start.origin.is_empty() && !start.theirs;
        if let Err(why) = self.post(&id, Words { text: start.text, pictures: start.pictures, foreign, ..Default::default() }, window, cx) {
            self.chats.retain(|c| c.known.id != id);
            return Err(why);
        }
        cx.notify();
        Ok(id)
    }

    /// Sends one more message of a feature's to a chat that is at rest. One that is not in memory is opened again.
    pub fn send_to(&mut self, id: &str, text: String, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.send_words(id, text, true, window, cx)
    }

    /// The same, also with what the person wrote.
    pub fn send_words(&mut self, id: &str, text: String, foreign: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if self.chat_mut(id).is_none() {
            let known = self.saved.chats.iter().find(|c| c.id == id).cloned().ok_or("This chat is gone.")?;
            self.keep(Chat { known, unread: true, ..Default::default() });
        }
        let chat = self.chat_mut(id).ok_or(GONE)?;
        if chat.running() || chat.shortening {
            return Err("This chat is still at work.".into());
        }
        chat.may_put()?;
        self.post(id, Words { text, foreign, ..Default::default() }, window, cx)
    }

    /// Stops a chat if it works, and forgets about it. What was said stays in the history. OMP's copy of what a helper said
    /// goes, for nobody opens it again.
    pub fn drop_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let over = self.chats.iter().map(|c| &c.known).chain(&self.saved.chats).any(|known| known.id == id && helper(known, &self.current));
        self.stop(id.into(), window, cx);
        // Nobody hears what comes after this, so what it used is written down now.
        if self.chat_mut(id).is_some_and(|c| c.running()) {
            self.end(id, End::Stopped, None, window, cx);
        }
        self.saved.chats.retain(|c| c.id != id);
        if self.current != id {
            self.chats.retain(|c| c.known.id != id);
        }
        self.save(window, cx);
        if over {
            self.forget_sessions(vec![id.into()], false, window, cx);
        }
        cx.notify();
    }

    /// Says something to a chat's OMP, in its own words.
    pub fn to_omp(&mut self, id: &str, words: &Value) {
        if let Some(link) = self.chat_mut(id).and_then(|c| c.link.as_ref()) {
            link.send(words);
        }
    }

    /// Takes OMP back to where the chat goes on from: in a new copy, and where the person went back. Gives the reason if
    /// that does not work.
    pub(super) fn step_back(&mut self, id: &str, cx: &mut Context<Self>) -> Task<Option<String>> {
        let Some(chat) = self.chat_mut(id) else { return Task::ready(None) };
        // It stays until OMP has the next message, which may take another try.
        chat.back = chat.source.take().and_then(|s| s.before).or_else(|| chat.place(chat.messages.len()));
        // A fork whose messages could not be read still goes on from its own place.
        if chat.back.is_none() && !chat.known.cut.is_empty() {
            chat.back = Some(Place::Entry(chat.known.cut.clone()));
        }
        chat.left = None;
        let Some((back, link)) = chat.back.clone().zip(chat.link.as_ref()) else { return Task::ready(None) };
        let (entries, id) = (link.call(json!({ "type": "get_entries" })).1, id.to_string());
        cx.spawn(async move |this, cx| {
            // Without an answer OMP is gone, which ends the message by itself.
            let said = entries.await.ok()?;
            let entry = match place_in(&said, &back) {
                Ok(entry) => entry?,
                Err(why) => {
                    // It would not work the next time either.
                    let _ = this.update(cx, |this, _| this.chat_mut(&id).into_iter().for_each(|c| c.back = None));
                    return Some(why);
                }
            };
            let moved = this.update(cx, |this, _| {
                let chat = this.chat_mut(&id)?;
                chat.back = Some(Place::Entry(entry.clone()));
                Some(chat.link.as_ref()?.call(json!({ "type": "navigate_tree", "entryId": entry })).1)
            });
            let moved = moved.ok().flatten()?;
            moved.await.ok().and_then(|answer| refusal(&answer)).map(|why| format!("The chat could not go back. {why}"))
        })
    }

    /// What the person is writing to the chat on screen, as it would be sent.
    pub fn in_box(&self, cx: &App) -> (String, Vec<Arc<Image>>) {
        let words = self.boxed(cx).packed();
        (words.text, words.pictures)
    }

    /// The same as it stands in the box.
    pub fn boxed(&self, cx: &App) -> Words {
        Words { text: self.input.read(cx).value().to_string(), ..self.chat().map(|c| c.draft.clone()).unwrap_or_default() }
    }

    /// Puts words, quotes and pictures in the box in place of what is there, ready to go on with.
    pub fn set_box(&mut self, words: Words, window: &mut Window, cx: &mut Context<Self>) {
        let (id, text) = (self.current.clone(), words.text.clone());
        self.chat_mut(&id).into_iter().for_each(|c| c.draft = Words { text: String::new(), ..words.clone() });
        self.write(text, window, cx);
    }

    /// Whether the person wrote something to a chat that is not sent.
    pub fn wrote(&self, chat: &Chat, cx: &App) -> bool {
        let here = self.current == chat.known.id && (self.quoting_reply(cx) || !self.boxed(cx).is_empty());
        here || chat.adding > 0 || chat.unsent() || !chat.draft.is_empty()
    }

    /// Lets go of what the person wrote to this chat, whether it is still on screen or not.
    pub fn empty_box(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_mut(id).into_iter().for_each(|c| c.draft = Words::default());
        if self.current == id {
            self.input.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    /// The last thing that was said in a chat, if it is in memory.
    pub fn last_of(&self, id: &str) -> Option<&Message> {
        self.chats.iter().find(|c| c.known.id == id)?.messages.last()
    }

    /// Every question that waits for the person, whichever folder, chat or swarm it is from. `answer` answers one.
    pub fn questions(&self) -> impl Iterator<Item = (&Known, &Ask)> {
        self.chats.iter().flat_map(|c| c.asks().iter().map(move |ask| (&c.known, ask)))
    }
}

#[cfg(test)]
mod tests {
    use super::{End, Known, Message, Place, helper, place_in};
    use serde_json::json;

    #[test]
    fn a_chat_that_cannot_go_back_says_so() {
        let user = |id: &str, text: &str| json!({ "type": "message", "id": id, "message": { "role": "user", "content": text } });
        let has = |entries: Vec<_>| json!({ "success": true, "data": { "entries": entries, "leafId": entries.last().map(|e: &serde_json::Value| e["id"].clone()) } });
        let one = Place::Said("one".into(), 0);
        let whole = json!({ "success": true, "data": { "entries": [user("a", "one"), { "type": "message", "id": "b", "parentId": "a", "message": { "role": "user", "content": "two" } }], "leafId": "b" } });
        assert_eq!(place_in(&whole, &one), Ok(Some("a".into())));
        assert_eq!((place_in(&whole, &Place::Entry("b".into())), place_in(&whole, &Place::Entry("c".into()))), (Ok(Some("b".into())), Ok(None)));
        // OMP that has nothing of the chat is back at its start.
        assert_eq!(place_in(&has(vec![]), &one), Ok(None));
        assert!(place_in(&whole, &Place::Said("three".into(), 0)).unwrap_err().starts_with("OMP cannot find"));
        let failed = |error: &str| place_in(&json!({ "success": false, "error": error }), &one).unwrap_err();
        assert!(failed("The response exceeds the transport limit").starts_with("The chat is too large to go back in it. If you try again"));
        assert!(failed("no session").starts_with("The chat could not go back. no session If you try again"));
    }

    #[test]
    fn only_what_a_helper_said_goes_from_omp_too() {
        let known = |origin: &str, hidden: bool| Known { id: "one".into(), origin: origin.into(), hidden, ..Default::default() };
        assert!(helper(&known("check", true), "two"));
        // The person may write on in the one on screen, and rows of lists and runs of jobs lead to theirs.
        assert!(!helper(&known("check", true), "one"));
        assert!(![known("", false), known("versus", false), known("many", true), known("jobs", true), Known { swarm: "team/1".into(), ..known("", true) }].iter().any(|k| helper(k, "two")));
    }

    #[test]
    fn a_copy_of_nothing_says_so() {
        let cut = |error: &str| Message { end: End::CutOff, error: Some(error.to_string().into()), ..Default::default() }.trouble();
        assert!(cut("Error: Session \"a\" not found.").contains("nothing to copy"));
        assert_eq!(cut("Error: out of memory"), "OMP ended before this was finished.");
    }
}
