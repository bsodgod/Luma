//! What to do about an answer that failed, and going back to say something else instead.

use super::{Chat, End, Message, Say, Words};
use crate::board::wait::{self, Again};
use crate::board::now;
use crate::look::*;
use crate::notice::News;
use crate::versus::REDACTED;
use crate::squad::next_try;
use crate::{Page, Luma, apikeys};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::Value;

/// The end of a conversation that was left. OMP still has it.
pub(super) struct Left {
    pub messages: Vec<Message>,
    /// What was in the box before.
    boxed: Words,
    /// "Plan first" was off, and came on with going back.
    planned: bool,
}

/// A message that OMP goes back to before.
#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    /// Its words as OMP has them, and how many with the same words come after it.
    Said(SharedString, usize),
    /// OMP's name for it, which holds also when OMP went back already.
    Entry(String),
}

const KEY_GONE: &str = "No answer was saved. A key or password in it was not kept, so write it again.";

impl Message {
    /// Only the history has it, and in the place of a key or a password there stands that it was taken out. The model would
    /// get those words.
    pub(super) fn hides(&self) -> bool {
        self.end == End::Unsaved && !self.heard() && self.prompt.contains(REDACTED)
    }

    /// How it ended, if that needs words.
    pub(super) fn ending(&self) -> Option<&'static str> {
        Some(match self.end {
            End::Stopped if self.taken.is_none() => "Stopped before the model got it.",
            End::Stopped => "Stopped.",
            End::Failed if self.error.is_none() => "This message failed.",
            End::CutOff => "OMP ended before this was finished.",
            End::Unsaved if self.hides() => KEY_GONE,
            End::Unsaved if self.taken.is_none() && self.pictures.is_empty() => "No answer was saved. If a picture went with it, that is gone.",
            End::Unsaved => "No answer was saved.",
            _ => return None,
        })
    }

    /// It can be asked once more as it is. What was cut short is only gone on with, if the model got it.
    pub(super) fn repeats(&self) -> bool {
        match self.end {
            End::Failed | End::Unsaved => true,
            End::Stopped | End::CutOff => self.taken.is_none(),
            End::Running | End::Done => false,
        }
    }
}

/// What the box says after going back to a message, with what it said before.
pub(super) fn back(m: &Message, boxed: Words) -> Words {
    Words::from(m).above(boxed)
}

fn same(a: &Words, b: &Words) -> bool {
    a.clone().packed().text == b.clone().packed().text && a.pictures.iter().map(|p| p.id()).eq(b.pictures.iter().map(|p| p.id()))
}

/// Whether all of these words still stand in the box, and not only as a part of others.
pub(super) fn holds(now: &Words, old: &Words) -> bool {
    let (text, words) = (&now.text, old.text.trim());
    let whole = |at: usize| (at == 0 || text[..at].ends_with('\n')) && !text[at + words.len()..].starts_with(char::is_alphanumeric);
    (words.is_empty() || text.match_indices(words).any(|(at, _)| whole(at))) && old.quotes.iter().all(|q| now.quotes.contains(q)) && old.pictures.iter().all(|p| now.pictures.iter().any(|n| n.id() == p.id()))
}

impl Chat {
    /// Leaves out what was said from message `i` on. Gives what the box says then: that message, before what it said `now`.
    pub(super) fn go_back(&mut self, i: usize, now: Words) -> Words {
        let mut messages = self.messages.split_off(i);
        let planned = self.left.as_ref().is_some_and(|left| left.planned);
        let (mine, boxed) = match self.left.take() {
            Some(left) => {
                // What going back the first time put there is not the person's own, unless they changed it.
                let mine = if same(&now, &back(&left.messages[0], left.boxed.clone())) { left.boxed.clone() } else { now };
                messages.extend(left.messages);
                (mine, left.boxed)
            }
            None => (now.clone(), now),
        };
        let words = back(&messages[0], mine);
        self.left = Some(Left { messages, boxed, planned });
        words
    }

    /// Takes that back. Gives what the box says then: what was there before, or what the person wrote since, which it says
    /// `now`.
    pub(super) fn go_forward(&mut self, now: Words) -> Option<Words> {
        let left = self.left.take()?;
        let untouched = now.is_empty() || same(&now, &back(&left.messages[0], left.boxed.clone()));
        self.messages.extend(left.messages);
        Some(match left.boxed {
            boxed if untouched => boxed,
            boxed if holds(&now, &boxed) => now,
            boxed => now.packed().above(boxed),
        })
    }

    /// Where OMP has to go back to, to be as if nothing was said from message `at` on. None if it has nothing of that.
    pub fn place(&self, at: usize) -> Option<Place> {
        let mut rest = self.messages.iter().chain(self.left.iter().flat_map(|l| &l.messages)).skip(at).filter_map(|m| m.taken.as_ref());
        let Some(first) = rest.next() else { return self.back.clone() };
        Some(Place::Said(first.clone(), rest.filter(|words| *words == first).count()))
    }

    /// Makes the last message one that is being answered, if it can be asked once more. True if OMP goes on from its answer,
    /// which it does only from one that failed. Else OMP gets the message anew, in place of the one it has.
    pub(super) fn once_more(&mut self) -> Option<bool> {
        let at = self.messages.len().checked_sub(1).filter(|at| self.messages[*at].repeats())?;
        let again = self.messages[at].taken.is_some() && self.messages[at].end == End::Failed;
        if !again {
            (self.back, self.left) = (self.place(at), None);
            let m = &mut self.messages[at];
            (m.taken, m.reply, m.last, m.tools) = Default::default();
        }
        let m = &mut self.messages[at];
        (m.end, m.error, m.code, m.until, m.fault, m.counted) = (End::Running, None, 0, None, None, m.tokens);
        Some(again)
    }

    /// OMP has more of the conversation than the screen, and goes back with the next message.
    pub(super) fn apart(&self) -> bool {
        self.left.is_some() || self.back.is_some()
    }
}

/// The model's service stopped it on purpose. These are the words that `refusals.mjs` knows too.
pub fn refused(error: &str) -> bool {
    let words = [
        "refusal (", "refusal:", "cyber_policy", "trusted access for cyber", "flagged by safety filters", "flagged as potentially violating", "request blocked by google",
        "finish reason: safety", "finish reason: prohibited_content", "finish reason: blocklist", "finish reason: spii", "finish reason: image_safety", "finish reason: image_prohibited_content",
        "content_filter", "guardrail_violation",
    ];
    let low = error.to_lowercase();
    words.iter().any(|w| low.contains(w)) || low == "refusal" || error.lines().any(|l| l.trim_end().ends_with("Refusal"))
}

/// The model takes nothing more for now, because a plan or an account is at its limit.
pub(super) fn used_up(code: u16, error: &str) -> bool {
    let says = ["usage limit", "usage_limit", "rate limit", "rate_limit", "limit reached", "limit will reset", "hit your limit", "quota", "too many requests"];
    !refused(error) && (code == 429 || matches!(code, 0 | 400 | 403) && says.iter().any(|w| error.to_lowercase().contains(w)))
}

/// Something that the message names could not go along, so no model got it. Sending the same again changes nothing.
fn unsent(error: &str) -> bool {
    error.contains("out of the message")
}

/// What a failure means, by the number the model's service gave it.
pub(super) fn meaning(code: u16, error: &str) -> &'static str {
    if let Some(said) = apikeys::meaning(error) {
        return said;
    }
    let error = error.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| error.contains(w));
    match code {
        _ if refused(&error) => "A safety check of the model's maker stopped this.",
        403 if used_up(code, &error) => "Your limit for this model is used up for now.",
        401 | 403 => "This account is not signed in any more, or may not use this model.",
        402 => "This account has no credit left.",
        404 => "The model is not there, or this account cannot use it.",
        413 => "The chat has become too long for this model.",
        429 => "Your limit for this model is used up for now, or it gets too many questions at once.",
        500.. => "The model's service has a problem of its own.",
        _ if says(&["context length", "too long", "maximum context", "context window"]) => "The chat has become too long for this model.",
        _ if unsent(&error) => "This message was not sent.",
        _ if says(&["limit", "quota"]) => "Your limit for this model is used up for now.",
        _ if says(&["network", "fetch", "econn", "enotfound", "socket", "connect", "timed out", "timeout"]) => "The model could not be reached. Is this computer online?",
        _ => "The model did not take this message.",
    }
}

/// What can be done about an answer that did not end well.
pub(super) struct Ways {
    pub again: bool,
    /// The model of another account to try, and whether it is paid by use beside a plan.
    pub other: Option<(String, bool)>,
    pub go_on: bool,
    pub sign_in: bool,
    /// Its API key is still off.
    pub key: bool,
    pub limit: Option<Limit>,
}

/// A plan that is used up, once it is known when it is back.
pub(super) struct Limit {
    pub text: String,
    /// The chat can go on by itself then, or does so already.
    pub can: bool,
    pub waits: bool,
}

/// Whether a chat can still go on by itself with the model it has now, or what became of the one it waits for.
fn still(w: &Again, now: Option<&str>) -> Result<(), &'static str> {
    match now {
        Some(now) if now == w.model => Ok(()),
        Some(_) => Err("another one now"),
        None => Err("not there any more"),
    }
}

const TURNED_DOWN: &str = "The model refused this. Say something else instead.";

impl Luma {
    fn try_again(&mut self, model: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.current.clone();
        match self.retry(&id, model, window, cx) {
            Ok(true) => {
                window.clear_notifications(cx);
                self.sync_picker(window, cx);
            }
            Ok(false) => {}
            Err(error) => self.fail(error, window, cx),
        }
    }

    /// Goes on from where the last answer of a chat failed, or asks anew what has no answer, with another model if one is
    /// given. Says whether there was something to ask again.
    pub(super) fn retry(&mut self, id: &str, model: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Result<bool, String> {
        let picked = model.is_some();
        let last = self.last_of(id);
        // The same words are not passed on until some model takes them.
        if last.is_some_and(|m| m.end == End::Failed && m.turned_down()) {
            return Err(TURNED_DOWN.into());
        }
        if last.is_some_and(Message::hides) {
            return Err(KEY_GONE.into());
        }
        let model = model.or_else(|| self.model_of(self.chats.iter().find(|c| c.known.id == id))).ok_or(self.no_model())?;
        self.apikeys_allowed(&model)?;
        self.seen_by(&model, last.map_or(&[][..], |m| &m.pictures))?;
        // An OMP that runs does not see that the person signed in meanwhile.
        if let Some(chat) = self.chat_mut(id).filter(|c| !c.running() && !c.shortening && c.messages.last().and_then(|m| m.error.as_deref()).is_some_and(apikeys::wants_sign_in)) {
            chat.rest();
        }
        self.connect(id, &model, window, cx)?;
        if picked {
            self.set_model(id, model.clone());
        }
        let Some(chat) = self.chat_mut(id).filter(|c| !c.running() && !c.shortening) else { return Ok(false) };
        let effort = chat.known.effort.level(&chat.levels);
        let Some(again) = chat.once_more() else { return Ok(false) };
        let Some(m) = chat.messages.last() else { return Ok(false) };
        // Only what a part of Luma wrote is more than what shows. It names no file and gives OMP no order.
        let (foreign, pictures) = (m.has_more(), m.pictures.clone());
        let (text, about) = (m.whole.clone().unwrap_or_else(|| m.prompt.to_string()), if m.prompt.is_empty() { "[picture]".into() } else { m.prompt.to_string() });
        chat.known.foreign |= foreign;
        chat.notice.clear();
        if let Err(error) = self.deliver(id, &model, Say { text, about, effort, pictures }, again, window, cx) {
            self.end(id, End::Failed, Some(error), window, cx);
        } else if let Some(words) = self.last_of(id).map(|m| m.prompt.clone()) {
            self.jobs_went_on(id, &words, window, cx);
        }
        self.note(id, window, cx);
        self.remeasure_last(id, cx);
        Ok(true)
    }

    /// Has the model go on with an answer that was stopped.
    pub(super) fn go_on_with(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.post(id, Words { text: self.resume_words(id).into(), ..Default::default() }, window, cx)
    }

    /// When the plan that ended a chat's last answer is back, if one did. Unknown is None inside.
    fn plan_back(&self, chat: &Chat) -> Option<Option<u64>> {
        let m = chat.messages.last().filter(|m| !chat.running() && m.end == End::Failed && !m.turned_down())?;
        used_up(m.code, m.error.as_deref().unwrap_or_default()).then(|| m.until.or_else(|| self.back_at(&self.model_of(Some(chat))?)))
    }

    fn limit(&self, chat: &Chat) -> Option<Limit> {
        // The time is that of the model that failed.
        let model = self.model_of(Some(chat)).filter(|m| *m == chat.model)?;
        let until = self.plan_back(chat)??;
        let (now, who) = (now(), wait::seller(&self.state.snapshot, &model));
        let next = self.board.wait.chats.iter().find(|w| w.chat == chat.known.id).and_then(|w| w.at);
        let mut text = if until > now { format!("{who} is used up until {}.", wait::clock(until, now)) } else { format!("{who} should be back now.") };
        if let Some(at) = next {
            text += &format!(" This chat goes on by itself at {}, if Luma is open and the PC is awake.", wait::clock(at, now));
        }
        Some(Limit { text, can: next.is_some() || until > now && next_try(now, Some(until), 0).is_some(), waits: next.is_some() })
    }

    /// Has a chat go on by itself once its plan is back, or takes that back.
    pub(super) fn wait_for_plan(&mut self, id: &str, on: bool, cx: &mut Context<Self>) -> Result<(), String> {
        self.board.wait.chats.retain(|w| w.chat != id);
        if on {
            let chat = self.chats.iter().find(|c| c.known.id == id);
            let model = self.model_of(chat).ok_or(self.no_model())?;
            let until = chat.and_then(|c| self.plan_back(c)).flatten();
            let at = next_try(now(), until, 0).ok_or("It is not known when this plan is back, or that takes too long.")?;
            self.board.wait.chats.push(Again { chat: id.into(), model, at: Some(at), waits: 0 });
        }
        self.remeasure_last(id, cx);
        cx.notify();
        Ok(())
    }

    /// Chats that wait for their plan go on now, if their time has come. The clock decides, so sleep does not matter.
    pub fn wake_chats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<_> = self.chats.iter().map(|c| c.known.id.clone()).collect();
        ids.iter().for_each(|id| self.give_words_back(id, window, cx));
        self.catch_up(window, cx);
        for mut w in std::mem::take(&mut self.board.wait.chats) {
            let (id, due) = (w.chat.clone(), w.at.is_some_and(|at| at <= now()));
            // One that is gone from the list needs nothing more.
            let Some(chat) = self.chats.iter().find(|c| c.known.id == id) else { continue };
            // While the person is going back in it, nothing is sent there by itself. Without the list of models nobody knows
            // which one it has.
            if chat.running() || chat.loading || chat.went_back() || !self.loaded {
                self.board.wait.chats.push(w);
                continue;
            }
            // It got its answer, or something else is wrong with it.
            let Some(until) = self.plan_back(chat) else { continue };
            if let Err(why) = still(&w, self.model_of(Some(chat)).as_deref()) {
                let title = if chat.known.title.is_empty() { "New chat" } else { &chat.known.title };
                let why = format!("'{title}' does not go on by itself any more, because its model is {why}.");
                self.report(&id, false, Err(why), window, cx);
                self.remeasure_last(&id, cx);
                continue;
            }
            if due {
                (w.at, w.waits) = (None, w.waits + 1);
                self.board.wait.chats.push(w);
                if let Err(why) = self.retry(&id, None, window, cx) {
                    self.board.wait.chats.retain(|w| w.chat != id);
                    self.fail(why, window, cx);
                }
                continue;
            }
            if w.at.is_none() {
                w.at = next_try(now(), until, w.waits);
                if w.at.is_none() {
                    self.chat_news(&id, News::Failed, window, cx);
                }
                self.remeasure_last(&id, cx);
            }
            if w.at.is_some() {
                self.board.wait.chats.push(w);
            }
        }
    }

    /// The ways on from a chat's last answer, if it did not end well.
    pub(super) fn ways(&self, chat: &Chat) -> Option<Ways> {
        let m = chat.messages.last().filter(|_| !chat.running() && !chat.loading && !self.in_swarm(chat))?;
        Some(match m.end {
            // It is over for these words, whoever would get them.
            End::Failed if m.turned_down() || m.error.as_ref().is_some_and(|e| unsent(e)) => return None,
            End::Failed => {
                let now = self.model_of(Some(chat));
                let used = now.as_ref().unwrap_or(&chat.known.model).split('/').next().unwrap_or_default().to_string();
                let (s, gone) = (&self.state.snapshot, now.is_none());
                let mut all = s.accounts_by_use();
                // Another model of the same account comes first, if the one of this chat is gone.
                all.sort_by_key(|a| a.provider != used);
                let signed_out = gone && !all.iter().any(|a| a.provider == used);
                let other = all.into_iter().filter(|a| (gone || a.provider != used) && wait::may_follow(&used, &a.provider)).map(|a| (format!("{}/{}", a.provider, a.first_model), s.may_cost(&a.provider))).find(|(m, _)| s.choices().contains(m));
                let error = m.error.as_deref().unwrap_or_default();
                Ways { again: !gone, other, go_on: false, sign_in: matches!(m.code, 401 | 403) && !used_up(m.code, error) || signed_out || apikeys::wants_sign_in(error), key: apikeys::key_is_off(error) && apikeys::waits(s, &used), limit: self.limit(chat) }
            }
            End::Running | End::Done => return None,
            // The box says why, and what to do about it.
            _ if m.hides() || self.model_of(Some(chat)).is_none() => return None,
            _ => Ways { again: m.repeats(), other: None, go_on: !m.repeats(), sign_in: false, key: false, limit: None },
        })
    }

    /// The buttons under an answer that did not end well.
    pub(super) fn ways_on(&self, i: usize, cx: &mut Context<Self>) -> Option<Div> {
        let chat = self.chat().filter(|c| i + 1 == c.messages.len() && !c.running())?;
        let m = &chat.messages[i];
        if m.hides() || m.end == End::Failed && m.error.as_ref().is_some_and(|e| unsent(e)) {
            let back = button("again-edit", "Edit the message").primary().on_click(cx.listener(move |this, click: &ClickEvent, window, cx| if click.click_count() < 2 { this.edit_message(i, window, cx) }));
            return Some(row().pt_2().child(back));
        }
        let ways = self.ways(chat)?;
        let limit = ways.limit.unwrap_or(Limit { text: String::new(), can: false, waits: false });
        let then = limit.can.then(|| {
            let b = if limit.waits { button("again-stay", "Do not go on by itself").outline() } else { button("again-then", "Go on by itself then").primary() };
            b.on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                // After the first click the other button stands in the same place.
                if click.click_count() > 1 {
                    return;
                }
                let id = this.current.clone();
                if let Err(why) = this.wait_for_plan(&id, !limit.waits, cx) {
                    this.fail(why, window, cx);
                }
            }))
        });
        let sign_in = ways.sign_in.then(|| button("again-sign-in", "Sign in").primary().on_click(cx.listener(|this, _, window, cx| this.go(Page::Providers, window, cx))));
        let again = ways.again.then(|| button("again", "Try again").map(|b| if ways.sign_in || ways.key || limit.can { b.outline() } else { b.primary() }).on_click(cx.listener(|this, _, window, cx| this.try_again(None, window, cx))));
        // What may cost money says so on its button.
        let other = ways.other.map(|(model, paid)| button("again-other", crate::cyber::with(format!("Try with {}{}", model.rsplit('/').next().unwrap_or(&model), if paid { " (API key)" } else { "" }), &model)).outline().on_click(cx.listener(move |this, _, window, cx| this.try_again(Some(model.clone()), window, cx))));
        let go_on = ways.go_on.then(|| button("again-go-on", "Continue").outline().on_click(cx.listener(|this, _, window, cx| {
            let id = this.current.clone();
            if let Err(error) = this.go_on_with(&id, window, cx) {
                this.fail(error, window, cx);
            }
        })));
        let key = ways.key.then(|| self.apikeys_button("again-key", cx).map(|b| if ways.sign_in { b.outline() } else { b.primary() }));
        let text = Some(limit.text).filter(|t| !t.is_empty()).map(|t| say(t).pt_2());
        Some(col().children(text).child(row().flex_wrap().gap_2().pt_2().children(sign_in).children(key).children(then).children(again).children(other).children(go_on)))
    }

    /// Takes the chat back to before a message and puts its words in the box, to say something else. OMP goes back only
    /// with the next message, so that nothing is lost if there is none.
    pub(super) fn edit_message(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        // The quotes over the box move, and the card knows them by their place.
        self.settle_quote(window, cx);
        let (id, now) = (self.current.clone(), self.boxed(cx));
        let Some(chat) = self.chat_mut(&id).filter(|c| !c.running() && !c.shortening && !c.loading && i < c.messages.len()) else { return };
        let words = chat.go_back(i, now);
        // It was to show a plan before it changes anything, and is so again.
        let plans = !chat.known.plans && chat.left.as_ref().is_some_and(|left| crate::ahead::planned(&left.messages[0]));
        self.drop_quote(cx);
        self.set_box(words, window, cx);
        self.show_messages(cx);
        if plans {
            self.ahead_ask(&id, window, cx);
            // Also if the person is still asked about it: it was off before, so that is what "Return" goes back to.
            self.chat_mut(&id).and_then(|c| c.left.as_mut()).into_iter().for_each(|left| left.planned = true);
        }
        cx.notify();
    }

    /// Puts back what was left out, and what was in the box before. What was written since stays.
    fn return_to_end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_quote(window, cx);
        let (id, now) = (self.current.clone(), self.boxed(cx));
        let Some(chat) = self.chat_mut(&id).filter(|c| !c.running() && !c.shortening) else { return };
        let planned = chat.left.as_ref().is_some_and(|left| left.planned);
        let Some(boxed) = chat.go_forward(now) else { return };
        if planned && let Err(why) = self.ahead_set(&id, false, window, cx) {
            self.fail(why, window, cx);
        }
        self.drop_quote(cx);
        self.set_box(boxed, window, cx);
        self.show_messages(cx);
        cx.notify();
    }

    pub(super) fn left_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let left = self.chat()?.left.as_ref()?;
        let count = left.messages.len();
        let text = format!("You went back. {} left out from here on.", if count == 1 { "One message is".into() } else { format!("{count} messages are") });
        let back = button("return", "Return").ghost().on_click(cx.listener(|this, _, window, cx| this.return_to_end(window, cx)));
        Some(row().w_full().h(px(28.)).gap_2().child(div().flex_1().min_w_0().truncate().child(small().child(text))).children(self.left_files(cx)).child(back).into_any_element())
    }
}

pub(super) fn refusal(answer: &Value) -> Option<String> {
    (answer["success"] != true || answer["data"]["cancelled"] == true).then(|| answer["error"].as_str().unwrap_or("OMP did not say why.").to_string())
}

#[cfg(test)]
mod tests {
    use super::{Again, Chat, End, KEY_GONE, Message, Place, Words, meaning, refused, still, unsent, used_up};
    use crate::ahead::planned;
    use crate::chat::ToolState;
    use crate::chat::quote::Quote;
    use gpui_kit::{Image, ImageFormat};
    use std::sync::Arc;

    fn said(prompt: &str) -> Message {
        Message { prompt: prompt.to_string().into(), taken: Some(prompt.to_string().into()), end: End::Done, ..Default::default() }
    }

    fn typed(text: &str) -> Words {
        Words { text: text.into(), ..Default::default() }
    }

    fn prompts(chat: &Chat) -> Vec<&str> {
        chat.messages.iter().map(|m| m.prompt.as_ref()).collect()
    }

    #[test]
    fn going_back_loses_nothing() {
        let mut chat = Chat { messages: ["one", "two", "three"].map(said).into(), ..Default::default() };
        let mine = Words { quotes: vec![Quote { text: "a quote".into(), reply: "why?".into() }], ..typed("my own") };
        let words = chat.go_back(2, mine.clone());
        assert_eq!((words.text.as_str(), words.quotes.len(), prompts(&chat)), ("three\n\nmy own", 1, vec!["one", "two"]));
        // Further back: the words of the wrong message do not stay in the box.
        let words = chat.go_back(1, words);
        assert_eq!((words.text.as_str(), prompts(&chat)), ("two\n\nmy own", vec!["one"]));
        // Those that were changed do.
        assert_eq!(chat.go_back(0, typed("two, but better")).text, "one\n\ntwo, but better");
        // Emptied, there is nothing new to keep.
        let boxed = chat.go_forward(typed(" ")).unwrap();
        assert_eq!((boxed.text.as_str(), &boxed.quotes, prompts(&chat)), ("my own", &mine.quotes, vec!["one", "two", "three"]));
        assert!(chat.go_forward(typed("")).is_none() && !chat.apart());
    }

    #[test]
    fn a_message_that_brought_a_plan_brings_one_again() {
        let tool = |title: &str| crate::chat::Tool { id: "t".into(), title: title.into(), says: String::new(), args: Default::default(), state: ToolState::Done, said: String::new(), step: Default::default() };
        let with = |titles: &[&str]| Message { tools: titles.iter().map(|t| tool(t)).collect(), ..said("one") };
        assert!(planned(&with(&["read a.rs", "show_plan"])) && !planned(&with(&["read show_plan"])) && !planned(&with(&[])));
        // That it came on with going back is known until the person returns, however often they go back.
        let mut chat = Chat { messages: ["one", "two"].map(said).into(), ..Default::default() };
        chat.go_back(1, typed(""));
        chat.left.as_mut().unwrap().planned = true;
        chat.go_back(0, typed(""));
        assert!(chat.left.unwrap().planned);
    }

    #[test]
    fn return_keeps_what_was_written_since() {
        let quote = |text: &str| Quote { text: text.into(), reply: "why?".into() };
        let mine = Words { quotes: vec![quote("first")], ..typed("my own") };
        let after = |change: &dyn Fn(Words) -> Words, mine: &Words| {
            let mut chat = Chat { messages: ["one", "two"].map(said).into(), ..Default::default() };
            let now = change(chat.go_back(1, mine.clone()));
            let boxed = chat.go_forward(now).unwrap();
            (boxed.text, boxed.quotes.iter().map(|q| q.text.clone()).collect::<Vec<_>>())
        };
        let pair = |text: &str, quotes: &[&str]| (text.to_string(), quotes.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(after(&|w| w, &mine), pair("my own", &["first"]));
        assert_eq!(after(&|_| typed(""), &mine), pair("my own", &["first"]));
        // What was there before still is, so it does not come twice.
        assert_eq!(after(&|w| Words { text: format!("{} and more", w.text), ..w }, &mine), pair("two\n\nmy own and more", &["first"]));
        assert_eq!(after(&|_| typed("two, but better"), &typed("")), pair("two, but better", &[]));
        // It was deleted, so it comes back below the new words, and a quote written since stays too.
        assert_eq!(after(&|_| Words { quotes: vec![quote("since")], ..typed("new") }, &mine), pair("my own", &["since", "first"]));
        assert_eq!(after(&|_| typed("new"), &typed("my own")), pair("new\n\nmy own", &[]));
        // Letters of another word are not what was there.
        assert_eq!(after(&|_| typed("is it done?"), &typed("it")), pair("is it done?\n\nit", &[]));
        assert_eq!(after(&|_| typed("items"), &typed("it")), pair("items\n\nit", &[]));
    }

    #[test]
    fn return_keeps_another_picture() {
        let picture = |byte: u8| Arc::new(Image::from_bytes(ImageFormat::Png, vec![byte]));
        let with = |byte: u8| Words { pictures: vec![picture(byte)], ..typed("my own") };
        let mut chat = Chat { messages: ["one", "two"].map(said).into(), ..Default::default() };
        let now = chat.go_back(1, with(1));
        // The person took theirs out and put another one in. Theirs comes back below it.
        let boxed = chat.go_forward(Words { pictures: with(2).pictures, ..now }).unwrap();
        assert_eq!(boxed.pictures.iter().map(|p| p.bytes[0]).collect::<Vec<_>>(), [2, 1]);
    }

    #[test]
    fn omp_goes_back_to_what_was_left_out() {
        let mut chat = Chat { messages: ["go on", "two", "go on", "go on"].map(said).into(), ..Default::default() };
        chat.messages[1].taken = None;
        assert_eq!((chat.place(4), chat.place(0)), (None, Some(Place::Said("go on".into(), 2))));
        chat.go_back(1, typed(""));
        // The new message is there already when OMP is told, and it never had the second one.
        chat.messages.push(Message { prompt: "go on".into(), ..Default::default() });
        assert_eq!(chat.place(2), Some(Place::Said("go on".into(), 1)));
        chat.left = None;
        assert_eq!(chat.place(2), None);
    }

    #[test]
    fn a_command_is_known_by_the_words_that_omp_has() {
        let command = Message { taken: Some("Say hello to you.".into()), ..said("/greet you") };
        let chat = Chat { messages: vec![said("one"), command], ..Default::default() };
        assert_eq!(chat.place(1), Some(Place::Said("Say hello to you.".into(), 0)));
    }

    #[test]
    fn asking_once_more_keeps_where_omp_goes_back_to() {
        let mut chat = Chat { messages: vec![said("one"), Message { end: End::Unsaved, reply: "Half".into(), ..said("two") }], ..Default::default() };
        assert_eq!(chat.once_more(), Some(false));
        let back = Some(Place::Said("two".into(), 0));
        assert!(chat.back == back && chat.messages[1].end == End::Running && chat.messages[1].reply.is_empty());
        // Stopped before OMP has it, there is nothing to go on with yet.
        chat.finish(End::Stopped, None);
        assert!(chat.messages[1].repeats() && chat.once_more() == Some(false) && chat.back == back);
        // From an answer that failed OMP goes on by itself.
        let mut chat = Chat { messages: vec![Message { end: End::Failed, reply: "Half".into(), ..said("one") }], ..Default::default() };
        assert!(chat.once_more() == Some(true) && chat.back.is_none() && chat.messages[0].reply == "Half");
        chat.finish(End::Done, None);
        assert_eq!(chat.once_more(), None);
    }

    #[test]
    fn what_no_model_got_is_asked_again() {
        let ended = |end, taken: bool| Message { end, taken: taken.then(|| "one".into()), ..Default::default() };
        assert!(ended(End::Stopped, false).repeats() && ended(End::CutOff, false).repeats() && ended(End::Unsaved, true).repeats() && ended(End::Failed, true).repeats());
        assert!(!ended(End::Stopped, true).repeats() && !ended(End::CutOff, true).repeats() && !ended(End::Done, true).repeats());
        assert_eq!((ended(End::Stopped, true).ending(), ended(End::Stopped, false).ending()), (Some("Stopped."), Some("Stopped before the model got it.")));
    }

    #[test]
    fn a_chat_waits_only_for_the_plan_of_its_model() {
        let w = Again { chat: "one".into(), model: "plan/two".into(), at: Some(1), waits: 0 };
        assert_eq!((still(&w, Some("plan/two")), still(&w, Some("key/two")), still(&w, None)), (Ok(()), Err("another one now"), Err("not there any more")));
    }

    #[test]
    fn a_message_without_its_key_is_written_again() {
        let lost = |prompt: &str, end, taken: bool| Message { prompt: prompt.to_string().into(), end, taken: taken.then(|| "one".into()), ..Default::default() };
        let hidden = lost("Use --token=[secret removed]", End::Unsaved, false);
        // It still counts as one that has no answer, or there would be an offer to go on with that.
        assert!(hidden.hides() && hidden.repeats() && hidden.ending() == Some(KEY_GONE));
        assert!(!lost("Use --token=[secret removed]", End::Stopped, false).hides() && !lost("Use --token=[secret removed]", End::Unsaved, true).hides() && !lost("Use it", End::Unsaved, false).hides());
    }

    #[test]
    fn a_refusal_is_known_by_the_words_of_every_maker() {
        for said in [
            "Refusal", "Error: Refusal\nat the end", "Refusal (no details provided)", "Refusal: not this", "x cyber_policy y", "See Trusted Access for Cyber", "Your prompt was flagged as potentially violating our usage policy",
            "Content flagged by safety filters", "Request blocked by Google (OTHER)", "finish reason: SAFETY", "finish reason: BLOCKLIST", "finish reason: SPII", "finish reason: IMAGE_SAFETY", "finish reason: IMAGE_PROHIBITED_CONTENT",
            "incomplete: content_filter", "guardrail_violation: this was stopped",
        ] {
            assert!(refused(said) && !used_up(429, said), "{said}");
        }
        for said in ["ECONNREFUSED", "connection refused", "finish reason: length", "usage limit reached"] {
            assert!(!refused(said), "{said}");
        }
    }

    #[test]
    fn a_used_up_plan_is_told_from_other_failures() {
        for (code, said) in [(429, ""), (400, "mock limit reached"), (0, "Codex error: You have hit your ChatGPT usage limit"), (403, "Your quota is exhausted")] {
            assert!(used_up(code, said), "{code} {said}");
        }
        for (code, said) in [(400, "max_tokens is above the limit of 8192"), (500, "rate limit service down"), (401, "no"), (429, "Refusal (cyber): no"), (400, "The request was flagged: cyber_policy, usage limit")] {
            assert!(!used_up(code, said), "{code} {said}");
        }
    }

    /// Neither waits for a plan nor counts as a refusal, which would keep the same words from being sent again.
    #[test]
    fn a_missing_key_is_a_failure_of_its_own() {
        for said in ["Groq's API key is off, so this model cannot answer.", "The sign-in of your Claude plan does not work, and Claude's API key is off.", "There is no sign-in and no API key for Groq.", "Groq's API key was off or missing when this was asked. It is on now."] {
            assert!(!used_up(0, said) && !refused(said) && !unsent(said) && (meaning(0, said).contains("account") || meaning(0, said).contains("API key")), "{said}");
        }
    }

    #[test]
    fn failures_have_a_plain_meaning() {
        assert!(meaning(429, "").contains("limit") && meaning(401, "").contains("signed in") && meaning(503, "").contains("service"));
        assert!(meaning(0, "TypeError: fetch failed").contains("online") && meaning(400, "maximum context length is 8").contains("too long"));
        assert_eq!(meaning(400, "bad"), "The model did not take this message.");
        // Signing in again would not bring it back.
        assert!(meaning(403, "Your quota is exhausted").contains("used up") && meaning(403, "forbidden").contains("signed in"));
        assert!(meaning(403, "cyber_policy: no").contains("safety check") && meaning(0, "Refusal (cyber): no").contains("safety check") && !meaning(0, "Connection refused").contains("safety"));
    }
}
