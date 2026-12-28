//! A question on the side: the model answers from what it knows of the chat, and the chat does not change.

use super::again::holds;
use super::from_phone::{APART, NO_OMP};
use super::quote::own;
use super::told::short;
use super::{Chat, GONE, Words, mark, without_request};
use crate::look::*;
use crate::{Luma, apikeys};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Aside {
    /// Which question it is, for Luma.
    mark: String,
    /// OMP's name for it, which a second question goes on with.
    record: String,
    /// Who answers it.
    model: String,
    pub question: String,
    pub answer: String,
    pub busy: bool,
    pub error: String,
    /// What the person wrote for it in the box, until the answer is there.
    words: Option<Words>,
    /// Those are in the box again.
    back: bool,
    /// How it ended was not on screen yet.
    pub unseen: bool,
}

impl Aside {
    pub(super) fn grow(&mut self, text: &str) {
        if self.busy {
            self.answer += text;
        }
    }

    /// The OMP that was asked is gone, and with it what it knew about the question.
    pub(super) fn cut(&mut self) {
        self.record.clear();
        if std::mem::take(&mut self.busy) {
            self.error = "OMP ended before the answer was there.".into();
        }
    }

    /// The person's words, once, if they got no answer.
    fn give_back(&mut self) -> Option<Words> {
        let words = if self.busy { None } else { self.words.take() };
        let words = words.filter(|_| !self.error.is_empty());
        self.back |= words.is_some();
        words
    }

    /// Takes over how OMP says it stands; its latest question is the one that counts.
    pub(super) fn follow(&mut self, record: &Value) {
        let turn = record["followUps"].as_array().and_then(|t| t.last()).unwrap_or(record);
        let word = |key: &str| turn[key].as_str().unwrap_or_default().to_string();
        // It can still tell of one that was closed. OMP trims a letter that Rust does not.
        let bare = |text: &str| text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}').to_string();
        if turn["question"].as_str().is_some_and(|q| bare(q) != bare(&self.question)) {
            return;
        }
        self.record = record["id"].as_str().unwrap_or_default().into();
        self.busy = turn["status"] == "running";
        if !self.busy {
            self.answer = word("answer");
            self.error = if turn["status"] == "complete" { String::new() } else { Some(without_request(&word("error"))).filter(|e| !e.is_empty()).unwrap_or("The answer did not come.".into()) };
        }
    }
}

impl Luma {
    /// Asks what is in the box, without making it part of the chat.
    fn ask_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_quote(window, cx);
        let mut words = Words { pictures: vec![], ..self.boxed(cx) };
        words.text = words.text.trim().into();
        if words.text.is_empty() && words.quotes.iter().all(|q| q.reply.is_empty()) {
            return self.say("Write the question first, then press this instead of Send.", window, cx);
        }
        let (id, words) = (self.current.clone(), words.packed());
        if let Err(why) = self.put_aside(&id, words.text.clone(), window, cx) {
            return self.fail(why, window, cx);
        }
        if let Some(chat) = self.chat_mut(&id) {
            chat.draft.quotes.clear();
            chat.aside.iter_mut().for_each(|a| (a.words, a.unseen) = (Some(words.clone()), true));
        }
        self.write(String::new(), window, cx);
    }

    /// Asks a chat's model on the side, the one that the chat has now.
    pub(super) fn put_aside(&mut self, id: &str, question: String, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let chat = self.chats.iter().find(|c| c.known.id == id).ok_or(GONE)?;
        chat.link.as_ref().ok_or(NO_OMP)?;
        let model = self.model_of(Some(chat)).ok_or(self.no_model())?;
        let switched = self.switch(id, &model, window, cx)?;
        let (chat, mark) = (self.chat_mut(id).ok_or(GONE)?, mark());
        let record = chat.aside.take().map(|a| a.record).unwrap_or_default();
        chat.aside = Some(Aside { mark: mark.clone(), record, model: model.clone(), question, busy: true, ..Default::default() });
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let wrong = switched.await;
            // None once it was closed, or OMP was let go of.
            let asked = this.update(cx, |this, _| {
                let still = this.model_of(this.chats.iter().find(|c| c.known.id == id)).as_ref() == Some(&model);
                let chat = this.chat_mut(&id)?;
                let aside = chat.aside.as_ref().filter(|a| a.busy && a.mark == mark)?;
                if let Some(why) = wrong.or((!still).then(|| "The model was changed meanwhile. Ask once more.".into())) {
                    return Some(Err(why));
                }
                let mut ask = json!({ "type": "btw", "question": aside.question, "inject": false });
                if !aside.record.is_empty() {
                    ask["recordId"] = json!(aside.record);
                }
                Some(Ok(chat.link.as_ref()?.call(ask).1))
            });
            let wrong = match asked {
                Ok(Some(Ok(answer))) => match answer.await {
                    Ok(said) if said["success"] == true => return,
                    Ok(said) => apikeys::plain(said["error"].as_str().unwrap_or("The model did not take it.")),
                    Err(_) => "OMP stopped.".into(),
                },
                Ok(Some(Err(why))) => why,
                _ => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(aside) = this.chat_mut(&id).and_then(|c| c.aside.as_mut()).filter(|a| a.busy && a.mark == mark) else { return };
                (aside.busy, aside.error) = (false, wrong);
                this.give_words_back(&id, window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        Ok(())
    }

    /// Puts a question on the side that got no answer back into the box, before what is there. The card of a reply knows the
    /// quotes by their place, so that is waited for.
    pub(super) fn give_words_back(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.current == id;
        if here && self.quoting_reply(cx) {
            return;
        }
        let Some(words) = self.chat_mut(id).and_then(|c| c.aside.as_mut()).and_then(Aside::give_back) else { return };
        let boxed = if here { Some(words.above(self.boxed(cx))) } else { None };
        let Some(chat) = self.chat_mut(id) else { return };
        match boxed {
            Some(all) => {
                chat.draft = Words { text: String::new(), ..all.clone() };
                self.lay_down(all.text, window, cx);
            }
            None => chat.draft = words.above(std::mem::take(&mut chat.draft)),
        }
        cx.notify();
    }

    /// Closes it. What got no answer goes back into the box first, and if that has to wait, so does this.
    pub(super) fn close_aside(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id) else { return };
        if let Some(aside) = chat.aside.as_mut().filter(|a| a.busy) {
            if let Some(link) = &chat.link {
                let record = Some(&aside.record).filter(|r| !r.is_empty());
                link.send(&json!({ "id": "aside", "type": "btw_cancel", "recordId": record }));
            }
            (aside.busy, aside.error) = (false, "Closed before the answer was there.".into());
        }
        self.give_words_back(id, window, cx);
        if let Some(chat) = self.chat_mut(id) {
            chat.aside.take_if(|a| a.words.is_none());
        }
        cx.notify();
    }

    pub(super) fn aside_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let chat = self.chat().filter(|c| c.link.is_some() && !c.messages.is_empty() && !self.in_swarm(c))?;
        let busy = self.model().is_none() || chat.shortening || chat.apart() || chat.aside.as_ref().is_some_and(|a| a.busy);
        Some(
            Button::new("aside")
                .ghost()
                .small()
                .icon(Icon::empty().path("icons/message-circle-dashed.svg"))
                .tooltip(if chat.apart() { APART } else { "Ask on the side. The model answers now, and the chat does not change." })
                .accessibility_label("Ask on the side")
                .disabled(busy)
                .on_click(cx.listener(|this, _, window, cx| this.ask_aside(window, cx))),
        )
    }

    pub(super) fn aside_lines(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat: &Chat = self.chat()?;
        let aside = chat.aside.as_ref()?;
        let close = Button::new("aside-close").ghost().small().icon(IconName::Close).tooltip("Close").accessibility_label("Close the side question").on_click(cx.listener(|this, _, window, cx| {
            let id = this.current.clone();
            // The quotes over the box move, and the card knows them by their place.
            this.settle_quote(window, cx);
            this.close_aside(&id, window, cx);
        }));
        let head = row().w_full().h(px(28.)).gap_2().child(small().flex_none().max_w(relative(0.5)).truncate().child(format!("On the side, {}", short(&aside.model)))).child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(own(&aside.question))).child(close);
        let answer = (!aside.answer.trim().is_empty()).then(|| TextView::markdown("aside-text", aside.answer.trim().to_string()).selectable(true).on_link_click(Self::links(cx)));
        let wait = (aside.busy && aside.answer.is_empty()).then(|| Spinner::new().small());
        let error = (!aside.error.is_empty()).then(|| div().text_color(rgb(BAD)).child(aside.error.clone()));
        let asked = Words { text: aside.question.clone(), ..Default::default() }.above(Words::default());
        let back = (aside.back && holds(&self.boxed(cx), &asked)).then(|| small().child("Your question is back in the box."));
        let body = div().id("aside-body").w_full().max_h(px((Room::now().high * 0.3).min(260.))).overflow_y_scroll().pb_2().text_size(px(13.)).children(wait).children(answer).children(error).children(back);
        Some(col().w_full().child(head).child(body).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::Aside;
    use crate::chat::Words;
    use serde_json::json;

    #[test]
    fn the_latest_question_counts() {
        let mut a = Aside { busy: true, ..Aside::default() };
        a.follow(&json!({ "id": "r", "status": "running", "answer": "" }));
        a.grow("Two ");
        assert_eq!((a.record.as_str(), a.answer.as_str(), a.busy), ("r", "Two ", true));
        a.follow(&json!({ "id": "r", "status": "complete", "answer": "Two words" }));
        a.grow("late");
        assert_eq!((a.answer.as_str(), a.busy, a.error.as_str()), ("Two words", false, ""));
        a.follow(&json!({ "id": "r", "status": "complete", "answer": "Two words", "followUps": [{ "status": "error", "answer": "", "error": "no" }] }));
        assert_eq!((a.answer.as_str(), a.error.as_str()), ("", "no"));
    }

    #[test]
    fn a_question_without_an_answer_gives_its_words_back_once() {
        let asked = || Aside { busy: true, question: "why?".into(), words: Some(Words { text: "> a quote\n\nwhy?".into(), ..Default::default() }), ..Aside::default() };
        let mut a = asked();
        a.follow(&json!({ "id": "r", "question": "why?", "status": "running" }));
        assert!(a.give_back().is_none());
        // Not what became of a question that was closed before.
        a.follow(&json!({ "id": "q", "question": "how?", "status": "cancelled" }));
        assert!(a.busy);
        a.follow(&json!({ "id": "r", "question": "\u{feff}why? ", "status": "error", "error": "no\nraw-http-request=C:\\x" }));
        assert_eq!(a.error, "no");
        let words = a.give_back().unwrap().above(Words { text: "more".into(), ..Default::default() });
        assert_eq!((words.quotes.len(), words.text.as_str(), a.back), (1, "why?\n\nmore", true));
        assert!(a.give_back().is_none());
        let mut a = asked();
        a.follow(&json!({ "id": "r", "status": "complete", "answer": "So." }));
        assert!(a.give_back().is_none() && a.words.is_none() && !a.back);
        let mut a = asked();
        a.cut();
        assert!(a.give_back().is_some() && !a.error.is_empty());
    }
}
