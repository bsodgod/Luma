//! Messages written while an answer is still being worked on. They wait their turn, or go into the answer at its next step.

use super::pictures::parts;
use super::quote::unpack;
use super::{Chat, End, GONE, Message, PENDING, ToolState, Words, mark};
use crate::Luma;
use crate::features::Event;
use crate::history::said;
use crate::look::*;
use crate::recipes::{records, safe, shown};
use futures::future::join_all;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Default)]
pub(super) struct Next {
    pub waiting: Vec<Words>,
    /// The answer was stopped or failed, so they wait for the person too.
    pub paused: bool,
    /// These go into the running answer too, as soon as OMP may have them.
    pub soon: Vec<Words>,
    /// Given to OMP, which puts them into the running answer at its next step.
    pub given: Vec<Words>,
    /// The person took these back, and OMP has not said yet that it lets go of them. It may have taken them up already.
    pub leaving: Vec<Words>,
    /// The same for what a part of Luma said. Nobody gets that back into the box.
    pub slipped: Vec<String>,
    /// The last one the person took out, and where it stood. It can come back.
    pub dropped: Option<(usize, Words)>,
}

impl Next {
    /// The one OMP has now put into the answer.
    fn arrived(&mut self, text: &str) -> Option<Words> {
        if let Some(at) = self.slipped.iter().position(|t| t.trim() == text.trim()) {
            return Some(Words { text: shown(&self.slipped.remove(at)), foreign: true, ..Default::default() });
        }
        let all = [&mut self.given, &mut self.leaving];
        all.into_iter().find_map(|all| Some(plain(all.remove(all.iter().position(|w| w.text.trim() == text.trim())?))))
    }

    /// Those that OMP let go of wait again. It said to each of these words whether it did.
    pub fn returned(&mut self, said: &[(String, bool)]) {
        let mut back = vec![];
        for (text, _) in said.iter().filter(|(_, gone)| *gone) {
            back.extend(self.leaving.iter().position(|w| w.text == *text).map(|at| plain(self.leaving.remove(at))));
        }
        self.waiting.splice(0..0, back);
    }

    /// OMP is done, so what it did not let go of and did not use either waits again.
    pub fn left_over(&mut self) {
        let left: Vec<_> = std::mem::take(&mut self.leaving).into_iter().map(plain).collect();
        self.waiting.splice(0..0, left);
    }

    /// Nobody reads those that OMP still had, so they wait again, before the others.
    pub fn take_back(&mut self) {
        let given = std::mem::take(&mut self.leaving).into_iter().chain(std::mem::take(&mut self.given));
        let all: Vec<_> = given.map(plain).chain(std::mem::take(&mut self.soon)).collect();
        self.waiting.splice(0..0, all);
    }

    /// The answer they were to go into is over, so they are the next messages.
    pub fn too_late(&mut self) {
        let soon = std::mem::take(&mut self.soon);
        self.waiting.splice(0..0, soon);
    }

    /// The person stopped the answer. What was to go out after it or into it waits for them.
    pub fn hold(&mut self) {
        self.paused |= self.any();
    }

    pub fn drop_at(&mut self, at: usize) {
        if at < self.waiting.len() {
            self.dropped = Some((at, self.waiting.remove(at)));
        }
    }

    /// Without an answer that it can wait for, it is on hold: it must not go out by itself.
    pub fn undrop(&mut self, runs: bool) {
        if let Some((at, words)) = self.dropped.take() {
            self.waiting.insert(at.min(self.waiting.len()), words);
            self.paused |= !runs;
        }
    }

    /// A hold is for the messages that waited then, and not for those that come after them.
    pub fn hold_over(&mut self) {
        self.paused &= self.any();
    }

    pub fn any(&self) -> bool {
        !self.waiting.is_empty() || self.on_way().next().is_some()
    }

    /// Those on their way into the running answer.
    pub fn on_way(&self) -> impl Iterator<Item = &Words> {
        self.leaving.iter().chain(&self.given).chain(&self.soon)
    }
}

/// Takes one off the pictures on their way. Gives the wish to send once none is left, and drops it if one failed.
fn came(adding: &mut usize, wish: &mut Option<bool>, good: bool) -> Option<bool> {
    *adding = adding.saturating_sub(1);
    if !good {
        *wish = None;
    }
    wish.take_if(|_| *adding == 0)
}

/// As they were before they went to OMP.
fn plain(words: Words) -> Words {
    Words { text: shown(&words.text), ..words }
}

/// OMP runs its own commands only between answers, and the text of a skill or a note goes along only then, also under a
/// quote. With what a part of Luma wrote no note goes along at all.
fn commands(words: &Words) -> bool {
    unpack(&words.text).1.starts_with('/') || !words.foreign && !records(&words.text).is_empty()
}

impl Chat {
    /// Whether the answer can still take a message at its next step.
    pub(super) fn takes(&self, words: &Words) -> bool {
        // Before OMP has the prompt there is no answer.
        self.link.is_some() && !self.shortening && !commands(words) && self.prompt.as_ref().is_some_and(|p| !p.starts_with(PENDING))
    }

    /// Whether the first of the waiting messages can go out by itself.
    fn can_send_next(&self) -> bool {
        !self.running() && !self.shortening && !self.loading && !self.next.paused && !self.next.waiting.is_empty()
    }

    /// Whether the model is not being asked, but will be again. It may refuse what it is asked, and OMP would ask it the
    /// same once more, at once, with a message that it still has.
    pub(super) fn between(&self) -> bool {
        !self.asked && (self.lingers || self.messages.last().is_some_and(|m| m.end == End::Running && m.tools.iter().any(|t| t.state == ToolState::Running)))
    }
}

impl Luma {
    /// Sends what is in the box. While an answer runs it waits for its end, or goes in at its next step with `now`.
    pub fn send(&mut self, now: bool, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current.clone();
        self.settle_quote(window, cx);
        // It goes out once the pictures are there.
        if let Some(chat) = self.chat_mut(&id).filter(|c| c.adding > 0) {
            chat.send_after = Some(now);
            return cx.notify();
        }
        let mut words = self.boxed(cx);
        words.text = words.text.trim().into();
        if !words.is_empty() && self.chat().is_some_and(|c| self.in_swarm(c) && self.watch_hears(c)) {
            return match self.watch_boxed(words, window, cx) {
                Ok(()) => self.empty_box(&id, window, cx),
                Err(why) => self.fail(why, window, cx),
            };
        }
        let works = self.chat().and_then(|c| c.agent.as_ref()).is_some_and(|a| a.works);
        if words.is_empty() || !works && self.model().is_none() || self.chat().is_none_or(|c| c.loading || self.in_swarm(c)) {
            // The line under the box says why.
            return cx.notify();
        }
        if words.mute() {
            return self.say("Write something to go with the quote.", window, cx);
        }
        if let Some(wish) = super::fill::fill_typed(&words.text).filter(|_| words.pictures.is_empty()) {
            if self.fill_by_word(wish, window, cx) {
                self.empty_box(&id, window, cx);
            }
            return;
        }
        let agent = self.chat().is_some_and(|c| c.agent.is_some());
        if agent {
            match self.agent_takes(&id, &words.text, cx) {
                Ok(true) => {}
                Ok(false) => return self.empty_box(&id, window, cx),
                Err(why) => return self.fail(why, window, cx),
            }
        }
        // The next new chat starts with it too.
        if let Some(model) = self.model().filter(|_| !agent) {
            self.saved.model = model;
        }
        match self.accept(&id, words.packed(), window, cx) {
            Ok(Some(last)) if now => self.press_now(last, window, cx),
            Ok(_) => {}
            Err(error) => return self.fail(error, window, cx),
        }
        if let Some(chat) = self.chat_mut(&id) {
            chat.draft = Words::default();
        }
        self.trail_sent();
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// A picture is there, or could not be added. What waited for it goes out now, unless something is wrong with it.
    pub(super) fn picture_came(&mut self, id: &str, good: bool, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.current == id;
        let Some(chat) = self.chat_mut(id) else { return };
        let Some(now) = came(&mut chat.adding, &mut chat.send_after, good) else { return };
        if here {
            return self.send(now, window, cx);
        }
        // Another chat is on screen, so the text is in the draft.
        let words = Words { text: chat.draft.text.trim().into(), ..chat.draft.clone() };
        if words.is_empty() || words.mute() || chat.known.model.is_empty() || chat.loading || !chat.known.swarm.is_empty() {
            return;
        }
        let sent = self.accept(id, words.packed(), window, cx).and_then(|at| {
            self.chat_mut(id).into_iter().for_each(|c| c.draft = Words::default());
            at.filter(|_| now).map_or(Ok(()), |at| self.send_now(id, at, false, window, cx))
        });
        if let Err(why) = sent {
            self.fail(why, window, cx);
        }
    }

    /// Sends a message, or gives back its place among those that wait for the answer to end.
    pub(super) fn accept(&mut self, id: &str, mut words: Words, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<usize>, String> {
        self.goto_pin(id, &mut words, cx)?;
        let chat = self.chat_mut(id).ok_or(GONE)?;
        chat.next.hold_over();
        if chat.running() || chat.shortening {
            chat.next.waiting.push(words);
            let last = chat.next.waiting.len() - 1;
            self.resume_soon(window, cx);
            return Ok(Some(last));
        }
        self.post(id, words, window, cx).map(|_| None)
    }

    /// The same for a part of Luma: into the answer that runs, or as the next message if there is none.
    pub fn put_in(&mut self, id: &str, text: String, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.chat_mut(id).ok_or(GONE)?.may_put()?;
        let at = self.accept(id, Words { text, foreign: true, ..Default::default() }, window, cx)?;
        at.map_or(Ok(()), |at| self.send_now(id, at, true, window, cx))
    }

    /// The same for the chat on screen.
    fn press_now(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current.clone();
        if let Err(error) = self.send_now(&id, at, false, window, cx) {
            self.fail(error, window, cx);
        }
    }

    /// Sends a waiting message at once: into the running answer, or as the next one if there is none. What OMP says to it
    /// later is only said in the chat when a `phone` asked for it.
    pub(super) fn send_now(&mut self, id: &str, at: usize, phone: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(chat) = self.chat_mut(id).filter(|c| at < c.next.waiting.len()) else { return Ok(()) };
        if !chat.running() && !chat.shortening {
            let words = chat.next.waiting.remove(at);
            return self.post_waiting(id, at, words, window, cx);
        }
        if !chat.takes(&chat.next.waiting[at]) {
            return Ok(());
        }
        let (model, pictures) = (chat.model.clone(), chat.next.waiting[at].pictures.clone());
        self.seen_by(&model, &pictures)?;
        let Some(chat) = self.chat_mut(id) else { return Ok(()) };
        let words = chat.next.waiting.remove(at);
        chat.next.soon.push(words);
        self.hand_soon(id, phone, window, cx);
        cx.notify();
        Ok(())
    }

    /// Gives OMP what is to go into the running answer, once it may have it.
    pub(super) fn hand_soon(&mut self, id: &str, phone: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id).filter(|c| c.between()) else { return };
        let Some(link) = &chat.link else { return };
        for words in std::mem::take(&mut chat.next.soon) {
            let theirs = if words.foreign { "" } else { &*words.text };
            let words = Words { text: safe("", &words.text, "", theirs, Path::new(chat.known.place())), ..words };
            let (answer, text) = (link.call(json!({ "type": "steer", "message": words.text, "images": parts(&words.pictures) })).1, words.text.clone());
            chat.next.given.push(words);
            let id = id.to_string();
            cx.spawn_in(window, async move |this, cx| {
                let Ok(answer) = answer.await else { return };
                if answer["success"] == false {
                    let _ = this.update_in(cx, |this, window, cx| {
                        let Some(chat) = this.chat_mut(&id) else { return };
                        if let Some(words) = chat.next.arrived(&text) {
                            chat.next.waiting.insert(0, words);
                        }
                        this.report(&id, phone, Err(answer["error"].as_str().unwrap_or("OMP refused the message.").to_string()), window, cx);
                    });
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// The model is about to be asked. What OMP got too late for that waits for the next tool.
    pub(super) fn hold_back(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id) else { return };
        chat.asked = true;
        let Some(link) = chat.link.as_ref().filter(|_| !chat.next.given.is_empty()) else { return };
        let ask = |w: &Words| (w.text.clone(), link.call(json!({ "type": "remove_queued_message", "message": w.text, "queue": "steering" })).1);
        let (texts, answers): (Vec<_>, Vec<_>) = chat.next.given.iter().map(ask).unzip();
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let answers = join_all(answers).await;
            let back: Vec<_> = texts.into_iter().zip(answers).map(|(text, a)| (text, a.is_ok_and(|a| a["data"]["removed"] == true))).filter(|b| b.1).collect();
            if back.is_empty() {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(chat) = this.chat_mut(&id) else { return };
                // The person may have taken some back meanwhile, which stay out of the answer.
                chat.next.returned(&back);
                let back: Vec<_> = back.iter().filter_map(|(text, _)| chat.next.arrived(text)).collect();
                chat.next.soon.splice(0..0, back);
                if !chat.running() {
                    chat.next.too_late();
                    this.send_waiting(&id, window, cx);
                }
                this.hand_soon(&id, false, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts something that was not written in the box into a running answer, at its next step. None if the answer cannot
    /// take it now; otherwise it says in time whether OMP took it, or nothing if OMP ended first. What OMP still has when
    /// a model refuses, it sends to that model at once with all that was refused, so this is only for a moment when the
    /// model is not being asked.
    pub fn slip_in(&mut self, id: &str, text: &str) -> Option<impl Future<Output = Option<bool>> + use<>> {
        let chat = self.chat_mut(id).filter(|c| c.takes(&Words { text: text.into(), foreign: true, ..Default::default() }))?;
        // It goes to an agent, for which nothing names a file or gives OMP an order, as in its task.
        let text = safe("", text, "", "", Path::new(chat.known.place()));
        let answer = chat.link.as_ref()?.call(json!({ "type": "steer", "message": text })).1;
        chat.next.slipped.push(text);
        Some(async move { answer.await.ok().map(|a| a["success"] != false) })
    }

    /// Takes that back if OMP has not used it yet, and says in time whether it did.
    pub fn slip_out(&mut self, id: &str, text: &str, cx: &mut Context<Self>) -> Option<Task<bool>> {
        let chat = self.chat_mut(id)?;
        let text = chat.next.slipped.iter().find(|t| shown(t) == text)?.clone();
        let answer = chat.link.as_ref()?.call(json!({ "type": "remove_queued_message", "message": text, "queue": "steering" })).1;
        let id = id.to_string();
        Some(cx.spawn(async move |this, cx| {
            let back = answer.await.is_ok_and(|a| a["data"]["removed"] == true);
            back && this.update(cx, |this, _| this.chat_mut(&id).is_some_and(|c| c.next.arrived(&text).is_some())).unwrap_or_default()
        }))
    }

    fn post_waiting(&mut self, id: &str, at: usize, words: Words, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let sent = self.post(id, words.clone(), window, cx);
        if let Some(chat) = self.chat_mut(id).filter(|_| sent.is_err()) {
            chat.next.waiting.insert(at, words);
            chat.next.paused = true;
        }
        cx.notify();
        sent
    }

    /// Sends the first waiting message once the answer is there.
    pub(super) fn send_waiting(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id).filter(|c| c.can_send_next()) else { return };
        // They were written for an answer that worked.
        if chat.messages.last().is_some_and(|m| m.end != End::Done) {
            chat.next.paused = true;
            return;
        }
        let words = chat.next.waiting.remove(0);
        if let Err(error) = self.post_waiting(id, 0, words, window, cx) {
            self.report(id, false, Err(error), window, cx);
        }
    }

    /// The message became a part of the conversation, so it gets its place there, and what follows answers it.
    pub(super) fn arrived(&mut self, id: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat_mut(id) else { return };
        let Some(words) = chat.next.arrived(text) else { return self.taken(id, Some(text), cx) };
        if let Some(m) = chat.messages.last_mut().filter(|m| m.end == End::Running) {
            m.end = End::Done;
        }
        if chat.prompt.is_none() {
            // The answer had just ended. This one ends with OMP coming to rest, for there is no prompt to be answered.
            (chat.prompt, chat.lingers) = (Some("given".into()), true);
        }
        let (model, known) = (chat.model.clone(), chat.known.clone());
        let changes = chat.messages.last_mut().map(Message::hand_on).unwrap_or_default();
        // The model needs a moment before its first step, so a copy made now is still from before it.
        let copied = matches!(changes, super::changes::State::None).then(|| self.copy_before(&known, cx));
        let Some(chat) = self.chat_mut(id) else { return };
        let mark = mark();
        chat.messages.push(Message { model: model.clone().into(), mark: mark.clone(), changes, joins: true, taken: Some(said(text).into()), ..Message::from(&words) });
        // It is the one that would be asked again, also after a restart.
        chat.known.foreign = words.foreign;
        let begun = self.begin_turn(&known, &model, &words.about(), false, None);
        self.note(id, window, cx);
        self.show_new(id, cx);
        self.happened(Event::Joined { chat: id }, window, cx);
        let (own, its) = (id.to_string(), mark.clone());
        cx.spawn(async move |this, cx| {
            let Some(copied) = copied else { return };
            let copied = copied.await;
            let _ = this.update(cx, |this, _| {
                let Some(chat) = this.chat_mut(&own) else { return };
                if let Some(at) = chat.delivered(&its).filter(|at| chat.messages[*at].end == End::Running) {
                    chat.copied(at, copied);
                }
            });
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let begun = begun.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let turn = this.saved_now(begun, window, cx).map(|b| b.turn);
                this.begun(&known, &mark, turn, window, cx);
            });
        })
        .detach();
    }

    /// Takes back what OMP has not used yet. Without that, a stopped OMP would start again with it. Says in time of which
    /// words OMP let go.
    pub(super) fn withdraw(&mut self, id: &str) -> Option<impl Future<Output = Vec<(String, bool)>> + use<>> {
        let chat = self.chat_mut(id)?;
        for text in std::mem::take(&mut chat.next.slipped) {
            chat.link.iter().for_each(|link| link.send(&json!({ "id": "slipped", "type": "remove_queued_message", "message": text, "queue": "steering" })));
        }
        chat.next.too_late();
        let link = chat.link.as_ref().filter(|_| !chat.next.given.is_empty())?;
        let ask = |w: &Words| (w.text.clone(), link.call(json!({ "type": "remove_queued_message", "message": w.text, "queue": "steering" })).1);
        let (texts, answers): (Vec<_>, Vec<_>) = chat.next.given.iter().map(ask).unzip();
        chat.next.leaving.append(&mut chat.next.given);
        // It also says no in the moment between taking one up and putting it into the answer, so that is no proof that it did.
        let gone = |answer: Result<Value, _>| answer.map_or(true, |a| a["data"]["removed"] == true);
        Some(async move { texts.into_iter().zip(join_all(answers).await.into_iter().map(gone)).collect() })
    }

    pub(super) fn take_back(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(back) = self.withdraw(id) else { return };
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let back = back.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(chat) = this.chat_mut(&id) {
                    chat.next.returned(&back);
                    if !chat.running() {
                        chat.next.left_over();
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Puts a waiting message back into the box, before what is there.
    fn edit_waiting(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        // The quotes over the box move, and the card knows them by their place.
        self.settle_quote(window, cx);
        let (id, now) = (self.current.clone(), self.boxed(cx));
        let Some(chat) = self.chat_mut(&id).filter(|c| at < c.next.waiting.len()) else { return };
        let words = chat.next.waiting.remove(at).above(now);
        self.set_box(words, window, cx);
        window.clear_notifications(cx);
        cx.notify();
    }

    /// What waits, above the box.
    pub(super) fn waiting_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(chat) = self.chat() else { return vec![] };
        let line = |label: &'static str, words: &Words| row().w_full().gap_2().h(px(28.)).child(small().flex_none().child(label)).child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(words.line()));
        let small_button = |id: (&'static str, usize), text: &'static str| Button::new(id).ghost().small().label(text);
        let given = chat.next.on_way().enumerate().map(|(i, words)| {
            let undo = small_button(("next-back", i), "Take back").on_click(cx.listener(|this, _, _, cx| {
                let id = this.current.clone();
                this.take_back(&id, cx);
            }));
            line("Goes in at the next step", words).child(undo).into_any_element()
        });
        // OMP takes back nothing that an agent was told.
        let told = chat.agent.iter().flat_map(|a| &a.told).map(|words| line("Goes in at the next step", words).into_any_element());
        let waiting = chat.next.waiting.iter().enumerate().map(|(i, words)| {
            let now = chat.takes(words) || !chat.running() && !chat.shortening;
            line(if i == 0 { "Next" } else { "Then" }, words)
                .children(now.then(|| small_button(("next-now", i), "Send now").on_click(cx.listener(move |this, _, window, cx| this.press_now(i, window, cx)))))
                .child(small_button(("next-edit", i), "Edit").on_click(cx.listener(move |this, _, window, cx| this.edit_waiting(i, window, cx))))
                .child(Button::new(("next-drop", i)).ghost().small().icon(IconName::Close).tooltip("Remove").on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                    let id = this.current.clone();
                    // The second half of a double click meets the next one, which has moved up.
                    if let Some(chat) = this.chat_mut(&id).filter(|_| click.click_count() < 2) {
                        chat.next.drop_at(i);
                    }
                    cx.notify();
                })))
                .into_any_element()
        });
        let mut lines: Vec<_> = given.chain(told).chain(waiting).collect();
        if chat.next.paused && !chat.next.waiting.is_empty() {
            let go = small_button(("next-go", 0), if chat.next.waiting.len() == 1 { "Send it" } else { "Send them" }).on_click(cx.listener(|this, _, window, cx| {
                let id = this.current.clone();
                if let Some(chat) = this.chat_mut(&id) {
                    chat.next.paused = false;
                }
                this.press_now(0, window, cx);
            }));
            lines.push(row().w_full().h(px(28.)).gap_2().child(div().flex_1().min_w_0().truncate().child(small().child("On hold. Nothing here goes out by itself."))).child(go).into_any_element());
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::{Next, commands};
    use crate::chat::{Chat, End, Message, Words};
    use gpui_kit::{Image, ImageFormat};
    use std::sync::Arc;

    #[test]
    fn a_message_waits_for_its_pictures() {
        let (mut adding, mut wish) = (2, None);
        // Nobody pressed Enter yet.
        assert_eq!(super::came(&mut adding, &mut wish, true), None);
        wish = Some(true);
        assert_eq!((super::came(&mut adding, &mut wish, true), adding, wish), (Some(true), 0, None));
        // One of two fails, so nothing goes out.
        (adding, wish) = (2, Some(false));
        assert_eq!((super::came(&mut adding, &mut wish, false), super::came(&mut adding, &mut wish, true)), (None, None));
    }

    #[test]
    fn a_command_waits_for_the_answer_to_end() {
        let commands = |text: &str, foreign| commands(&Words { text: text.into(), foreign, ..Default::default() });
        assert!(commands("/pdf x", false) && commands("> this\n\n/pdf x", true));
        assert!(!commands("see /pdf", false) && !commands("> /pdf\n\nWhat is that?", false));
        // A finding goes along with the person's words, and so only with a message of its own.
        assert!(commands("fix @finding:3", false) && !commands("fix @finding:3", true));
    }

    #[test]
    fn a_hold_ends_with_the_messages_it_was_for() {
        let held = |waiting: Vec<Words>| {
            let mut next = Next { waiting, paused: true, ..Default::default() };
            next.hold_over();
            next.paused
        };
        assert!(!held(vec![]) && held(vec![Words { text: "a".into(), ..Default::default() }]));
    }

    #[test]
    fn nothing_goes_out_after_a_stop() {
        let words = |text: &str| Words { text: text.into(), ..Default::default() };
        // The answer is done before OMP hears of the Stop.
        let after = |next: Next| {
            let mut chat = Chat { prompt: Some("w1".into()), messages: vec![Message::default()], next, ..Default::default() };
            chat.next.hold();
            chat.finish(End::Done, None);
            (chat.next.waiting.len(), chat.can_send_next())
        };
        assert_eq!((after(Next { waiting: vec![words("a")], ..Default::default() }), after(Next { soon: vec![words("a")], ..Default::default() })), ((1, false), (1, false)));
        // One that OMP had taken up is on hold too, once it let go of it.
        let mut next = Next { leaving: vec![words("a")], ..Default::default() };
        next.hold();
        next.hold_over();
        next.returned(&[("a".into(), true)]);
        assert!(next.paused && next.waiting.len() == 1);
        // There was nothing to hold, so the next message goes out.
        let mut next = Next::default();
        next.hold();
        assert!(!next.paused);
    }

    #[test]
    fn a_waiting_message_goes_out_only_at_rest() {
        let chat = |change: fn(&mut Chat)| {
            let mut chat = Chat { next: Next { waiting: vec![Words { text: "a".into(), ..Default::default() }], ..Default::default() }, ..Default::default() };
            change(&mut chat);
            chat.can_send_next()
        };
        assert!(chat(|_| {}));
        assert!(!chat(|c| c.loading = true) && !chat(|c| c.next.paused = true) && !chat(|c| c.shortening = true));
        assert!(!chat(|c| c.prompt = Some("w1".into())) && !chat(|c| c.next.waiting.clear()));
    }

    #[test]
    fn a_message_that_was_taken_out_comes_back_to_its_place() {
        let words = |text: &str, pictures| Words { text: text.into(), pictures, ..Default::default() };
        let picture = Arc::new(Image::from_bytes(ImageFormat::Png, vec![1]));
        for runs in [true, false] {
            let mut next = Next { waiting: vec![words("a", vec![]), words("b", vec![picture.clone()]), words("c", vec![])], ..Default::default() };
            next.drop_at(3);
            assert!(next.waiting.len() == 3 && next.dropped.is_none());
            next.drop_at(1);
            assert_eq!(next.waiting.len(), 2);
            next.undrop(runs);
            next.undrop(runs);
            assert_eq!(next.waiting.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
            assert!(Arc::ptr_eq(&next.waiting[1].pictures[0], &picture));
            // With no answer to wait for it would go out by itself.
            assert_eq!(next.paused, !runs);
        }
        // The others may be gone meanwhile.
        let mut next = Next { waiting: vec![words("a", vec![]), words("b", vec![])], ..Default::default() };
        next.drop_at(1);
        next.waiting.clear();
        next.undrop(true);
        assert_eq!(next.waiting.len(), 1);
    }

    #[test]
    fn a_message_arrives_once() {
        let words = |text: &str| Words { text: text.into(), ..Default::default() };
        let mut next = Next { waiting: vec![words("c")], given: vec![words("a"), words("b")], ..Default::default() };
        assert_eq!(next.arrived(" a\n").map(|w| w.text), Some("a".into()));
        assert!(next.arrived("a").is_none() && next.arrived("c").is_none());
        next.slipped = vec!["The person adds: d".into()];
        assert!(next.arrived("d").is_none() && next.arrived("The person adds: d").is_some() && next.slipped.is_empty());
        next.take_back();
        assert_eq!(next.waiting.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["b", "c"]);
    }

    #[test]
    fn a_message_taken_back_is_in_one_place() {
        let words = |text: &str| Words { text: text.into(), ..Default::default() };
        let next = || Next { waiting: vec![words("d")], leaving: vec![words("a"), words("b")], given: vec![words("c")], ..Default::default() };
        let waits = |next: &Next| next.waiting.iter().map(|w| w.text.clone()).collect::<Vec<_>>();
        let said = |all: &[(&str, bool)]| all.iter().map(|(text, gone)| (text.to_string(), *gone)).collect::<Vec<_>>();
        // OMP let go of one, and had the other already, which then comes as a part of the answer.
        let mut n = next();
        n.returned(&said(&[("a", true), ("b", false)]));
        assert_eq!((waits(&n), n.on_way().count()), (vec!["a".into(), "d".into()], 2));
        assert!(n.arrived("b").is_some() && n.arrived("b").is_none());
        n.left_over();
        assert_eq!(waits(&n), ["a", "d"]);
        // It never came, so it waits again, in the old order.
        let mut n = next();
        n.returned(&said(&[("a", false), ("b", false)]));
        assert_eq!(waits(&n), ["d"]);
        n.left_over();
        assert_eq!((waits(&n), n.leaving.len()), (vec!["a".into(), "b".into(), "d".into()], 0));
        // OMP is gone.
        let mut n = next();
        n.take_back();
        assert_eq!(waits(&n), ["a", "b", "c", "d"]);
    }
}
