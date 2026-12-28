//! Finding what was said in any chat, and going there.

use super::told::{folder_id, listed, mild, short, title, told_line};
use super::{Message, SharedString};
use crate::history::Said;
use crate::look::folder;
use crate::phone::Back;
use crate::saved::Known;
use crate::{Page, Luma, folders};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{Context, Window};
use serde_json::json;
use std::time::Duration;

/// How long a message stays marked after it was found.
const MARKED: Duration = Duration::from_millis(2500);
/// A phone finds the message by its first words.
const START: usize = 300;
/// So many chats that its list leaves out are found by their name.
const OLDER: usize = 30;

/// A message to go to, once its chat is read.
pub struct Goal {
    chat: String,
    said: Said,
}

/// Which message it was. The same words may have been sent more than once, and trying again counts anew in the history.
fn place(messages: &[Message], said: &Said) -> Option<usize> {
    let about = |m: &Message| if m.prompt.is_empty() { SharedString::from("[picture]") } else { m.prompt.clone() };
    let mut all = messages.iter().enumerate().filter(|(_, m)| about(m).trim() == said.prompt.trim()).map(|(i, _)| i);
    let first = all.next()?;
    Some(all.take(said.before).last().unwrap_or(first))
}

/// Of these chats the first ones that have all the words in their name, folder or model, and are in this folder if there is
/// one. The phone does the same with those it has.
fn named<'a>(chats: Vec<&'a Known>, query: &str, of: &str) -> Vec<&'a Known> {
    let query = query.to_lowercase();
    let fits = |c: &&Known| {
        let all = format!("{} {} {}", title(c), folder(&c.project), short(&c.model)).to_lowercase();
        query.split_whitespace().all(|word| all.contains(word)) && (of.is_empty() || folder_id(&c.project) == of)
    };
    chats.into_iter().filter(fits).take(OLDER).collect()
}

impl Luma {
    /// Opens a chat of any folder.
    pub fn open_anywhere(&mut self, known: Known, window: &mut Window, cx: &mut Context<Self>) {
        let project = known.project.clone();
        self.in_folder(&project, window, cx, move |this, window, cx| this.open_chat(known.clone(), window, cx));
    }

    /// Does something in a folder, which opens first if it is not the open one. That may ask about unsaved text, and a no
    /// to it leaves all as it is.
    pub fn in_folder(&mut self, project: &str, window: &mut Window, cx: &mut Context<Self>, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        if self.saved.project.as_deref() == Some(project) {
            return act(self, window, cx);
        }
        // One that is not there does not open. So nothing has to be given up for it.
        let stays = self.vault.unsaved(cx) && folders::look(project) != folders::Is::There;
        let project = project.to_string();
        let go = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.open_project(&project, window, cx);
            act(this, window, cx);
        };
        if stays { go(self, window, cx) } else { self.leaving_doc(window, cx, go) }
    }

    /// Goes to where something was said: in its chat, or in the history if the chat is gone.
    pub fn open_said(&mut self, said: Said, window: &mut Window, cx: &mut Context<Self>) {
        if said.id.starts_with("brought:") {
            return self.open_brought(&said, window, cx);
        }
        let Some(known) = self.saved.chats.iter().find(|c| c.id == said.chat).cloned() else { return self.read_turn(&said.id, window, cx) };
        let chat = known.id.clone();
        self.open_anywhere(known, window, cx);
        self.goal = Some(Goal { chat, said });
        self.reach(window, cx);
    }

    /// Goes to the message that was looked for, if its chat is on screen and read by now.
    pub(super) fn reach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(goal) = self.goal.take_if(|g| g.chat == self.current) else { return };
        let Some(chat) = self.chat() else { return };
        if chat.loading {
            self.goal = Some(goal);
            return;
        }
        // One that could not be read has said why.
        if chat.messages.is_empty() && chat.unread {
            return;
        }
        let Some(i) = place(&chat.messages, &goal.said) else {
            // The person went back in the chat since, or its beginning was shortened.
            return self.read_turn(&goal.said.id, window, cx);
        };
        self.scroller.update(cx, |s, cx| s.scroll_to_item(i, cx));
        self.show_found(i, cx);
    }

    /// Marks a message of the chat on screen for a moment.
    pub(super) fn show_found(&mut self, i: usize, cx: &mut Context<Self>) {
        let found = Some((self.current.clone(), i));
        self.found.clone_from(&found);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MARKED).await;
            let _ = this.update(cx, |this, cx| {
                if this.found == found {
                    this.found = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn read_turn(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Vault, window, cx);
        self.show_history(cx);
        self.open_turn(id, cx);
        window.clear_notifications(cx);
        self.say("This is no longer in a chat, so here it is from the history.", window, cx);
    }

    /// Only what is in a chat that is listed, or in an old one. A phone has no page for the rest. With it come the chats that
    /// its list leaves out, by their names, from the folder that was picked. Those are found also when the history does not
    /// answer.
    pub(super) fn find_for_phone(&self, query: &str, of: &str, back: Back, cx: &mut Context<Self>) {
        let (words, of) = (query.to_string(), of.to_string());
        self.find_said(query, false, cx, move |this, all, _| {
            let one = |said: &Said| {
                if let Some(turn) = said.id.strip_prefix("brought:") {
                    return Some(json!({ "old": turn, "chat": said.chat, "title": mild(&said.place), "text": mild(&said.text), "when": said.when }));
                }
                let known = this.saved.chats.iter().find(|c| c.id == said.chat)?;
                let start: String = said.prompt.trim().chars().take(START).collect();
                Some(json!({ "chat": known.id, "title": known.title, "folder": folder(&known.project), "folder_id": folder_id(&known.project), "text": said.text, "when": said.when, "start": start, "before": said.before }))
            };
            let open = |known: &Known| this.chats.iter().find(|c| c.known.id == known.id);
            let chats: Vec<_> = named(listed(&this.saved.chats).1, &words, &of).into_iter().map(|c| told_line(c, open(c), &folder_id(&c.project), this.ahead_waits(&c.id))).collect();
            let (found, why) = all.map_or_else(|why| (vec![], why), |all| (all.iter().filter_map(one).collect(), String::new()));
            back.give(Ok(json!({ "found": found, "chats": chats, "why": mild(&why) })));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Known, Message, OLDER, Said, folder_id, named, place};

    #[test]
    fn the_right_one_of_the_same_words() {
        let all: Vec<_> = ["go on", "why?", "go on", "", "go on"].map(|p| Message { prompt: p.into(), ..Default::default() }).into();
        let at = |prompt: &str, before| place(&all, &Said { prompt: prompt.into(), before, ..Default::default() });
        assert_eq!([at("go on", 0), at("go on ", 1), at("go on", 2), at("why?", 0)], [Some(0), Some(2), Some(4), Some(1)]);
        // Tried again, so the history has it more often than the chat.
        assert_eq!((at("why?", 3), at("[picture]", 0), at("what?", 0)), (Some(1), Some(3), None));
    }

    #[test]
    fn an_older_chat_is_found_by_its_name_its_folder_or_its_model() {
        let one = |title: &str, project: &str, model: &str| Known { title: title.into(), project: project.into(), model: model.into(), ..Default::default() };
        let all = [one("Boiler plan", "D:/house", "anthropic/claude-x"), one("", "D:/boat", "openai/gpt-x"), one("Plan the garden", "D:/house", "openai/gpt-x")];
        let found = |query: &str| named(all.iter().collect(), query, "").iter().map(|c| c.title.as_str()).collect::<Vec<_>>();
        assert_eq!((found("PLAN  house"), found("plan gpt"), found("new chat")), (vec!["Boiler plan", "Plan the garden"], vec!["Plan the garden"], vec![""]));
        // The name of the disk and of who sells the model are not on the phone.
        assert!(found("d:").is_empty() && found("openai").is_empty() && found("plan boat").is_empty());
        // The end of the list counts only what is in the folder that was picked.
        let many: Vec<_> = (0..OLDER + 5).map(|_| one("a", "D:/house", "")).chain([one("a", "D:/boat", "")]).collect();
        let of = |path: &str| named(many.iter().collect(), "a", &if path.is_empty() { String::new() } else { folder_id(path) }).len();
        assert_eq!([of(""), of("D:/house"), of("D:/boat"), of("D:/other")], [OLDER, OLDER, 1, 0]);
    }
}
