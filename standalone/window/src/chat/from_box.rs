//! What the small box does with chats (`quick`). It has no chat of its own on screen, so nothing here moves the page.

use super::start::Start;
use super::{Chat, End, Tool, Words};
use crate::Luma;
use crate::folders;
use crate::look::{BAD, DIM, WAIT};
use crate::refusals::Refused;
use crate::saved::Known;
use gpui_kit::*;

const COMMAND: &str = "What starts with / is a command for OMP. Ctrl+J takes it to the big window, where you can use it.";

impl Chat {
    /// Which message goes out once what was said before is read: what the box said meanwhile, but nothing that is on hold.
    fn said_meanwhile(&self) -> Option<usize> {
        (!self.next.paused && !self.next.waiting.is_empty()).then_some(0)
    }

    /// How its last answer stands, in a few words and a color, and whether something is still on its way.
    pub fn standing(&self) -> (String, u32, bool) {
        if self.loading {
            return ("Opening the chat…".into(), DIM, true);
        }
        let end = self.messages.last().map_or(End::Done, |m| m.end);
        let stays = self.next.paused && !self.next.waiting.is_empty();
        let failure = self.messages.last().and_then(|m| m.failure());
        match end {
            End::Running if self.asking() => ("It needs your answer in Luma.".into(), WAIT, false),
            End::Running if self.unsent() && !stays => ("Your message goes out after this answer.".into(), DIM, true),
            End::Running => {
                let tool = self.messages.last().and_then(|m| m.at());
                (tool.map_or("Working…".into(), Tool::line), DIM, true)
            }
            // It was written for an answer that worked, or it could not be sent.
            _ if stays => {
                let why = failure.unwrap_or_else(|| self.notice.clone());
                (format!("{why} Your message waits in Luma.").trim_start().into(), WAIT, false)
            }
            _ if self.messages.last().and_then(|m| m.refused.as_ref()).is_some_and(Refused::stands) => ("It looks like the model refused this.".into(), BAD, false),
            End::Done if self.unsent() => ("Your message goes out in a moment.".into(), DIM, true),
            End::Done => (String::new(), DIM, false),
            End::Stopped => ("Stopped.".into(), DIM, false),
            End::Failed | End::CutOff | End::Unsaved => (failure.unwrap_or_else(|| "There is no answer.".into()), BAD, false),
        }
    }
}

impl Luma {
    /// The model that new chats start with.
    pub fn usual_model(&self) -> Option<String> {
        self.model_of(None)
    }

    /// The model that answers next in a chat.
    pub fn next_model(&self, known: &Known) -> Option<String> {
        let open = self.chats.iter().find(|c| c.known.id == known.id);
        self.model_of(open.or(Some(&Chat { known: known.clone(), ..Default::default() })))
    }

    /// The chat to go on in: this one if it is still there, else the latest of the person's own.
    pub fn latest_chat(&self, first: Option<&str>) -> Option<&Known> {
        let own = |c: &&Known| c.own() && folders::there(&c.project);
        first.and_then(|id| self.saved.chats.iter().find(|c| c.id == id)).filter(own).or_else(|| self.saved.chats.iter().find(own))
    }

    /// Starts a chat with what is in the box, or says it in the chat `to`. There it waits while an answer is still on its
    /// way, or what was said before is still being read. Gives the ID of the chat.
    pub fn send_from_box(&mut self, to: Option<&str>, start: Start, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        if self.commands(&start.text) {
            return Err(COMMAND.into());
        }
        let Some(id) = to else { return self.start_chat(start, window, cx) };
        self.open_unseen(id, window, cx)?;
        let mut words = Words { text: start.text, pictures: start.pictures, ..Default::default() };
        self.goto_pin(id, &mut words, cx)?;
        match self.chat_mut(id).filter(|c| c.loading) {
            Some(chat) => {
                chat.next.hold_over();
                chat.next.waiting.push(words);
            }
            None => _ = self.accept(id, words, window, cx)?,
        }
        cx.notify();
        Ok(id.into())
    }

    /// Sends what the box said to a chat while that was being read.
    pub(super) fn send_from_box_now(&mut self, id: &str, phone: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.chat_mut(id).and_then(|c| c.said_meanwhile()) else { return };
        if let Err(why) = self.send_now(id, at, phone, window, cx) {
            self.report(id, phone, Err(why), window, cx);
        }
    }

    /// Takes what is in the box over to the big window, as a message that is not sent yet: into the chat `to`, or a new one.
    /// False if the window asks something first; then the box keeps it.
    pub fn take_over(&mut self, to: Option<&str>, with: Start, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dialog_open {
            self.say("Close the dialog first.", window, cx);
            return false;
        }
        match to {
            Some(id) => {
                self.open_work(id, window, cx);
                if self.current != id {
                    return false;
                }
            }
            None => {
                if self.saved.project.as_ref() != Some(&with.folder) {
                    self.open_project(&with.folder, window, cx);
                }
                // The Vault may ask first what becomes of a text there.
                if self.saved.project.as_ref() != Some(&with.folder) {
                    return false;
                }
                self.new_chat(window, cx);
                let id = self.current.clone();
                if let Some(model) = with.model {
                    self.set_model(&id, model);
                }
                self.choose_mode(&id, with.mode, window, cx);
            }
        }
        let before = self.input.read(cx).value();
        let text = [before.trim_end(), &with.text].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        self.write(text, window, cx);
        let id = self.current.clone();
        if let Some(chat) = self.chat_mut(&id) {
            chat.draft.pictures.extend(with.pictures);
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{BAD, Chat, End, WAIT, Words};
    use crate::chat::{Message, Tool, ToolState};

    #[test]
    fn a_chat_says_how_it_stands() {
        let chat = |end: End, error: Option<&str>| Chat { messages: vec![Message { end, error: error.map(|e| e.to_string().into()), ..Default::default() }], ..Default::default() };
        assert_eq!(chat(End::Running, None).standing().0, "Working…");
        let step = |says: &str, state| Tool { id: String::new(), title: "read src/a.rs".into(), says: says.into(), args: Default::default(), state, said: String::new(), step: Default::default() };
        let mut at_work = chat(End::Running, None);
        at_work.messages[0].tools = vec![step("Reading the notes", ToolState::Running), step("", ToolState::Done)];
        assert_eq!(at_work.standing().0, "\"Reading the notes\"");
        at_work.messages[0].tools = vec![step("", ToolState::Running)];
        assert_eq!(at_work.standing().0, "Reading a.rs");
        assert_eq!(chat(End::Done, None).standing().0, "");
        assert_eq!(chat(End::CutOff, Some("OMP ended.")).standing(), ("OMP ended.".into(), BAD, false));
        // An old one that is only being read does not look as if it answered.
        assert!(Chat { loading: true, ..Default::default() }.standing().2);
        assert_eq!(Chat::default().standing().0, "");
    }

    #[test]
    fn what_is_on_hold_does_not_go_out_when_a_chat_opens() {
        let mut chat = Chat::default();
        assert_eq!(chat.said_meanwhile(), None);
        chat.next.waiting.push(Words { text: "And then?".into(), ..Default::default() });
        assert_eq!(chat.said_meanwhile(), Some(0));
        chat.next.paused = true;
        assert_eq!(chat.said_meanwhile(), None);
    }

    #[test]
    fn a_message_that_does_not_go_out_is_not_passed_over() {
        let mut chat = Chat { messages: vec![Message { end: End::Running, ..Default::default() }], ..Default::default() };
        chat.next.waiting.push(Words { text: "And then?".into(), ..Default::default() });
        assert_eq!(chat.standing().0, "Your message goes out after this answer.");
        // The answer failed, so the next message was held back.
        (chat.messages[0].end, chat.messages[0].error, chat.next.paused) = (End::CutOff, Some("OMP ended.".into()), true);
        assert_eq!(chat.standing(), ("OMP ended. Your message waits in Luma.".into(), WAIT, false));
        // A chat that could not be opened again.
        (chat.messages, chat.notice) = (vec![], "It did not open.".into());
        assert_eq!(chat.standing().0, "It did not open. Your message waits in Luma.");
        // The next one runs, and the old one still waits.
        chat.messages.push(Message { end: End::Running, ..Default::default() });
        assert_eq!(chat.standing().0, "Working…");
    }
}
