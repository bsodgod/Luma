//! Which models get a question, and whether their names are hidden until the person chose.

use super::{MOST, Question, Versus, first_choice, memory};
use crate::chat::start::Source;
use crate::check::{Paid, name, paid};
use crate::dialog::{body, foot, once};
use crate::hub::Model;
use crate::look::*;
use crate::menu::Rows;
use crate::refusals::Refused;
use crate::usage::{Left, sign};
use crate::{Page, Luma};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::sync::Arc;

/// Models of an account that show before somebody searches, and how many a search shows in all.
const FIRST: usize = 3;
const SHOWN: usize = 60;

pub struct Form {
    /// The question; one that was asked before stays as it is.
    text: Entity<TextareaState>,
    /// What stood in the message box when it was opened.
    was: String,
    pictures: Vec<Arc<Image>>,
    folder: String,
    from: Option<Source>,
    /// The chat stays out of it, because a model refused something in it.
    alone: bool,
    /// There are pictures in the part of the chat that goes along.
    pictured: bool,
    own: Option<(String, String, u64)>,
    /// The chat whose message box it comes from, which is empty once it is sent.
    boxed: Option<String>,
    picked: Vec<String>,
    blind: bool,
    find: Entity<InputState>,
    /// How many more models the memory has room for.
    room: Option<usize>,
    sending: bool,
    wrong: Option<String>,
    _typing: [Subscription; 2],
}

/// What was typed and picked in a dialog that was closed without sending. What goes along is worked out anew, for the
/// chat may have gone on since.
pub struct Aside {
    text: Entity<TextareaState>,
    was: String,
    folder: String,
    boxed: Option<String>,
    picked: Vec<String>,
    blind: bool,
}

/// Something was typed beyond what the dialog opened with.
fn typed(text: &str, was: &str) -> bool {
    !text.trim().is_empty() && text.trim() != was.trim()
}

/// It comes back, unless something else stands in the message box by now. Then it waits until that is gone.
fn comes_back(was: &str, now: &str) -> bool {
    now.trim().is_empty() || now.trim() == was.trim()
}

impl Versus {
    /// Closes the dialog, by a click beside it or by Escape. What was typed comes back the next time.
    pub fn put_aside(&mut self) {
        let form = self.form.take().filter(|f| f.own.is_none());
        self.aside.extend(form.map(|f| Aside { text: f.text, was: f.was, folder: f.folder, boxed: f.boxed, picked: f.picked, blind: f.blind }));
    }

    /// Gives back what was put aside for this chat. Where no chat is on screen, it is the last one of the folder.
    fn take_back(&mut self, q: &Question, boxed: &Option<String>, cx: &App) -> Option<Aside> {
        self.aside.retain(|a| typed(&a.text.read(cx).value(), &a.was));
        let at = self.aside.iter().rposition(|a| q.own.is_none() && a.folder == q.folder && (boxed.is_none() || a.boxed == *boxed) && comes_back(&a.was, &q.text))?;
        Some(self.aside.remove(at))
    }

    /// Whether a question was typed that is not sent yet.
    pub(super) fn unsent(&self, cx: &App) -> bool {
        let all = self.form.iter().map(|f| (&f.text, &f.was)).chain(self.aside.iter().map(|a| (&a.text, &a.was)));
        all.into_iter().any(|(text, was)| typed(&text.read(cx).value(), was))
    }
}

impl Form {
    /// Asks the history whether something was refused that would go to these models.
    fn closed(&self, text: &str) -> Value {
        json!({ "op": "versus_closed", "folder": self.folder, "text": text, "source": self.from.as_ref().map(|s| &s.chat), "turn": self.own.as_ref().map(|own| own.2) })
    }

    /// Something was refused in the chat, so nobody gets a copy. A question of the person's can go without it.
    fn apart(&mut self) {
        match self.own {
            Some(_) => self.wrong = Some("Something before this question was refused, so it goes to nobody else.".into()),
            None => (self.from, self.alone) = (None, true),
        }
    }
}

/// Takes pictures, as far as that is known.
fn sees(m: &Model) -> bool {
    m.input.iter().any(|i| i == "image")
}

/// The models of an account that show: those that were picked and the first ones, or all that fit what is searched for.
fn shown<'a>(provider: &str, first: &str, models: impl Iterator<Item = &'a Model>, picked: &[String], words: &str) -> (Vec<&'a Model>, usize) {
    let id = |m: &Model| format!("{provider}/{}", m.id);
    let fits = |m: &&Model| words.split_whitespace().all(|w| format!("{} {}", id(m), m.name.as_deref().unwrap_or_default()).to_lowercase().contains(w));
    let mut all: Vec<_> = models.filter(fits).collect();
    if !words.is_empty() {
        return (all, 0);
    }
    all.sort_by_key(|m| (!picked.contains(&id(m)), m.id != first));
    let some = FIRST.max(all.iter().filter(|m| picked.contains(&id(m))).count()).min(all.len());
    let more = all.len() - some;
    all.truncate(some);
    (all, more)
}

impl Luma {
    /// The line in the menu of an answer. There is none under a refused one, or where something before it was refused.
    pub(super) fn versus_rows(&self, at: usize, rows: Rows) -> Rows {
        // The others would only get the line on screen.
        let whole = self.chat().and_then(|c| c.messages.get(at)).is_some_and(|m| !m.has_more());
        let free = whole && self.may_share(at).is_some() && !self.versus_barred(at) && self.chat().is_some_and(|c| !c.running());
        if free { rows.add("Ask others the same…", move |this, window, cx| this.versus_share(at, window, cx)) } else { rows }
    }

    /// Whether a model refused one of the first messages of the chat on screen.
    fn versus_barred(&self, most: usize) -> bool {
        self.chat().is_some_and(|c| c.messages.iter().take(most).any(|m| m.refused.as_ref().is_some_and(Refused::stands)))
    }

    /// Asks what is in the message box, or a new question.
    pub fn versus_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.page == Page::Chat || self.beside();
        let chat = self.chat().filter(|c| here && c.known.own());
        if chat.is_some_and(|c| c.running()) {
            return self.fail("Wait until this chat has its answer. Then others can go on from there too.".into(), window, cx);
        }
        let Some(folder) = chat.map(|c| c.known.project.clone()).or(self.saved.project.clone()).filter(|f| !f.is_empty()) else {
            return self.fail("Open a folder first. The models work in it.".into(), window, cx);
        };
        let alone = chat.is_some() && self.versus_barred(usize::MAX);
        let from = chat.filter(|c| !c.messages.is_empty() && !alone).map(|c| Source { chat: c.known.id.clone(), before: c.place(c.messages.len()) });
        let (text, pictures) = if chat.is_some() { self.in_box(cx) } else { Default::default() };
        let (boxed, before) = (chat.map(|c| c.known.id.clone()), chat.map_or(0, |c| c.messages.len()));
        self.versus_fill(Question { folder, text, pictures, from, own: None }, before, alone, boxed, window, cx);
    }

    /// Asks others what an answer of the chat on screen is about.
    fn versus_share(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((turn, model)) = self.may_share(at) else { return };
        let Some((chat, m)) = self.chat().and_then(|c| Some((c, c.messages.get(at)?))) else { return };
        // The first message has nothing before it that others would need.
        let from = (at > 0).then(|| Source { chat: chat.known.id.clone(), before: chat.place(at) });
        let q = Question { folder: chat.known.project.clone(), text: m.prompt.to_string(), pictures: m.pictures().to_vec(), from, own: Some((chat.known.id.clone(), model, turn)) };
        self.versus_fill(q, at, false, None, window, cx);
    }

    /// `before` is how many messages of the chat go along.
    fn versus_fill(&mut self, q: Question, before: usize, alone: bool, boxed: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(why) = self.history.stopped.clone() {
            return self.fail(format!("The answers would not be kept. {why}"), window, cx);
        }
        let now = if q.own.is_some() { None } else { self.model() };
        self.parts.versus.put_aside();
        let aside = self.parts.versus.take_back(&q, &boxed, cx);
        let s = &self.state.snapshot;
        let sees = |model: &str| q.pictures.is_empty() || s.accounts().iter().any(|a| model.strip_prefix(&format!("{}/", a.provider)).is_some_and(|id| s.models(&a.provider, &a.profile).iter().any(|m| m.id == id && sees(m))));
        let other = |model: &str| q.own.as_ref().is_none_or(|own| name(&own.1) != name(model));
        let mut picked = first_choice(s, &self.parts.versus.kept.now.models, now, |m| sees(m) && other(m));
        picked.truncate(MOST - usize::from(q.own.is_some()));
        let (mut words, mut blind) = (q.text.clone(), self.parts.versus.kept.now.blind);
        if let Some(a) = aside {
            let choices = s.choices();
            picked = a.picked.into_iter().filter(|m| choices.contains(m) && sees(m)).collect();
            (words, blind) = (a.text.read(cx).value().to_string(), a.blind);
        }
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("Ask something").auto_grow(3, 8));
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search models…"));
        let typing = |_: &mut Self, _: &InputEvent, cx: &mut Context<Self>| cx.notify();
        let _typing = [cx.subscribe(&text, move |this, _, event: &InputEvent, cx| typing(this, event, cx)), cx.subscribe(&find, move |this, _, event: &InputEvent, cx| typing(this, event, cx))];
        text.update(cx, |text, cx| {
            // Set as a value, the words would come after the cursor.
            text.insert(words, window, cx);
            if q.own.is_none() {
                text.focus(window, cx);
            }
        });
        let pictured = q.from.is_some() && self.chat().is_some_and(|c| c.messages.iter().take(before).any(|m| !m.pictures().is_empty()));
        let form = Form {
            text, was: q.text, pictures: q.pictures, folder: q.folder, from: q.from, alone, pictured, own: q.own, boxed, picked, find, _typing,
            blind, room: memory::room(), sending: false, wrong: None,
        };
        // The messages of a chat that was opened again do not say what was refused. The history does.
        if let Some(source) = form.from.clone() {
            self.versus_say(form.closed(""), window, cx, move |this, closed, _, _| {
                let form = this.parts.versus.form.as_mut().filter(|f| f.from.as_ref().is_some_and(|from| from.chat == source.chat));
                if closed == "chat" && let Some(form) = form {
                    form.apart();
                }
            });
        }
        self.parts.versus.form = Some(form);
        cx.notify();
    }

    fn versus_pick(&mut self, model: &str, cx: &mut Context<Self>) {
        let Some(form) = &mut self.parts.versus.form else { return };
        match form.picked.iter().position(|m| m == model) {
            Some(at) => drop(form.picked.remove(at)),
            None if form.picked.len() + usize::from(form.own.is_some()) < MOST => form.picked.push(model.into()),
            None => {}
        }
        form.wrong = None;
        cx.notify();
    }

    /// Sends it, unless a model refused the same question before.
    fn versus_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.parts.versus.form.as_mut().filter(|f| !f.sending) else { return };
        let text = form.text.read(cx).value().trim().to_string();
        if text.is_empty() && form.pictures.is_empty() {
            return;
        }
        (form.sending, form.wrong) = (true, None);
        let ask = form.closed(&text);
        self.versus_say(ask, window, cx, move |this, closed, window, cx| {
            // Another one that was opened since then was not sent.
            let Some(form) = this.parts.versus.form.as_mut().filter(|f| f.sending) else { return };
            form.sending = false;
            match closed.as_str() {
                Some("") => {}
                Some("text") => return form.wrong = Some("A model refused this question before, so it goes to nobody else.".into()),
                Some(_) => return form.apart(),
                None => return form.wrong = Some("The history does not answer, so nothing was sent.".into()),
            }
            let own = form.own.is_some();
            let (models, blind, boxed) = (form.picked.clone(), form.blind && !own, form.boxed.clone());
            let q = Question { folder: form.folder.clone(), text, pictures: form.pictures.clone(), from: form.from.clone(), own: form.own.clone() };
            match this.versus_send(q, models.clone(), blind, window, cx) {
                Ok(()) => {
                    this.parts.versus.form = None;
                    if let Some(chat) = boxed {
                        this.empty_box(&chat, window, cx);
                    }
                    let s = &this.state.snapshot;
                    let kept = models.into_iter().map(|m| { let paid = paid(s, m.split('/').next().unwrap_or_default()); (m, paid) }).collect();
                    let wishes = &mut this.parts.versus.kept.now;
                    if !own {
                        (wishes.models, wishes.blind) = (kept, blind);
                    }
                    this.versus_keep(window, cx);
                }
                Err(why) => this.parts.versus.form.iter_mut().for_each(|f| f.wrong = Some(why.clone())),
            }
        });
        cx.notify();
    }

    pub(super) fn versus_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some((model, how)) = &self.parts.versus.agree else { return self.versus_form(cx) };
        let cost = match how {
            Paid::Plan => None,
            Paid::Unknown => Some("Luma cannot tell how this account is paid, so it may cost money."),
            Paid::ByUse => Some("This account is paid by use (API key), so it costs money."),
        };
        let text = body("versus-agree").text_color(rgb(SOFT)).child(row().child(pill(model, name(model).to_string()))).child("This model gets the question and the answers, without the names of who wrote them, and says where they differ. It does not say which one is best.").children(cost);
        let yes = button("versus-agreed", "Compare").primary().on_click(cx.listener(|this, _, window, cx| {
            this.parts.versus.agree = None;
            this.versus_compare(true, window, cx);
        }));
        Some(self.modal(440., "Where do they disagree?", "", text, foot().justify_end().child(self.cancel("Cancel", cx)).child(yes), cx))
    }

    fn versus_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.parts.versus.form.as_ref()?;
        let (own, words) = (form.own.as_ref(), form.find.read(cx).value().trim().to_lowercase());
        let count = form.picked.len() + usize::from(own.is_some());
        let text = form.text.read(cx).value();
        let question = match own {
            Some(_) => div().px_3().py_2().rounded(px(8.)).bg(rgb(INSET)).child(div().line_clamp(4).text_ellipsis().child(if text.is_empty() { "[picture]".to_string() } else { text.to_string() })).into_any_element(),
            None => Textarea::new(&form.text).aria_label("Question").bg(rgb(INSET)).into_any_element(),
        };
        let along = match (&form.from, form.pictures.len()) {
            (Some(s), _) if s.before.is_some() => Some("Each model gets a copy of this chat, up to the question.".to_string()),
            (Some(_), _) => Some("Each model gets a copy of this chat. The chat stays as it is.".into()),
            _ if form.alone => Some("Something in this chat was refused, so the models get the question alone.".into()),
            (None, 0) => None,
            (None, 1) => Some("With one picture.".into()),
            (None, n) => Some(format!("With {n} pictures.")),
        };
        let blind_ones = || self.state.snapshot.accounts().into_iter().any(|a| self.state.snapshot.models(&a.provider, &a.profile).iter().any(|m| !sees(m)));
        let unseen = match form.pictures.is_empty() {
            false => Some("Models that cannot see pictures are not listed."),
            true if form.pictured && form.from.is_some() => Some("Models that cannot see pictures go without those in it."),
            true => None,
        };
        let along: Vec<_> = along.into_iter().chain(unseen.filter(|_| blind_ones()).map(String::from)).collect();
        let sent = col().flex_none().gap(px(6.)).child(question).children((!along.is_empty()).then(|| small().child(along.join(" "))));
        let blind = own.is_none().then(|| {
            let switch = Switch::new("versus-blind").small().checked(form.blind).accessibility_label("Hide the names until I choose").on_click(cx.listener(|this, on: &bool, _, cx| {
                this.parts.versus.form.iter_mut().for_each(|f| f.blind = *on);
                cx.notify();
            }));
            row().flex_none().justify_between().gap_3().child("Hide the names until I choose").child(switch)
        });
        let memory = form.room.filter(|_| !form.picked.is_empty()).map(|room| memory::hint(form.picked.len(), room)).map(|(text, much)| small().flex_none().when(much, |d| d.text_color(rgb(WAIT))).child(text));
        let wrong = form.wrong.clone().map(|why| div().flex_none().text_color(rgb(BAD)).child(why));
        let least = 2 - usize::from(own.is_some());
        let can = form.picked.len() >= least && !(text.trim().is_empty() && form.pictures.is_empty()) && !form.sending;
        let label = match form.picked.len() {
            0 => "Send".to_string(),
            1 if least > 1 => "Pick one more".to_string(),
            1 => "Send to 1 model".to_string(),
            n => format!("Send to {n} models"),
        };
        let send = button("versus-send", label).primary().disabled(!can).on_click(cx.listener(|this, _, window, cx| this.versus_submit(window, cx)));
        let before = button("versus-before", "Earlier questions").ghost().ml(px(-9.)).on_click(cx.listener(|this, _, window, cx| {
            this.parts.versus.put_aside();
            this.versus_open("", window, cx);
        }));
        let cancel = button("versus-cancel", "Cancel").outline().on_click(once(cx, |this, _, cx| {
            this.parts.versus.form = None;
            cx.notify();
        }));
        let of = own.map(|own| format!("They answer beside {}.", name(&own.1))).unwrap_or_default();
        let models = col().flex_none().gap(px(6.)).child(row().justify_between().gap_3().child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(SOFT)).child("Models")).child(small().child(format!("{count} of {MOST}")))).child(Input::new(&form.find).bg(rgb(INSET))).child(self.versus_models_list(form, &words, count, cx));
        let body = body("versus-form").child(sent).child(models).children(blind).children(memory).children(wrong);
        let foot = foot().flex_wrap().child(before).child(div().flex_1()).child(cancel).child(send);
        Some(self.modal(500., if own.is_some() { "Ask others the same" } else { "Ask several models" }, of, body, foot, cx))
    }

    /// The models by account, with what is left of each plan.
    fn versus_models_list(&self, form: &Form, words: &str, count: usize, cx: &mut Context<Self>) -> Div {
        let s = &self.state.snapshot;
        let mut left = SHOWN;
        let other = |id: &str| form.own.as_ref().is_none_or(|own| name(&own.1) != id);
        let accounts: Vec<_> = s.accounts().into_iter().filter_map(|a| {
            let models = s.models(&a.provider, &a.profile).iter().filter(|m| (form.pictures.is_empty() || sees(m)) && other(&m.id));
            let (models, more) = shown(&a.provider, &a.first_model, models, &form.picked, words);
            let models: Vec<_> = models.into_iter().take(left).collect();
            left -= models.len();
            if models.is_empty() {
                return None;
            }
            let whole = s.left(&a.provider);
            let head = row().justify_between().gap_3().pt(px(8.)).pb(px(2.)).child(small().min_w_0().truncate().child(a.label.clone())).child(sign(whole.as_ref(), s.paid(&a.provider)));
            let key = paid(s, &a.provider) == Paid::ByUse;
            let rows: Vec<_> = models.into_iter().map(|m| {
                let model = format!("{}/{}", a.provider, m.id);
                let on = form.picked.contains(&model);
                let own = s.left_for(&model).filter(|l| whole.as_ref().is_none_or(|w| l.pct < w.pct) || Left::is_low(l) && whole.is_none());
                // The box gives its words a line as high as the letters, which cuts a "g".
                let words = row().w_full().min_w_0().gap_2().mt(px(-2.)).line_height(px(18.)).child(dot(maker(&model))).child(div().flex_1().min_w_0().truncate().child(m.id.clone())).children(crate::cyber::access(&model).map(|all| small().flex_none().child(all))).children(own.map(|l| sign(Some(&l), ""))).children(key.then(|| small().flex_none().child("(API key)")));
                let label = format!("{}{}", m.id, if key { " (API key)" } else { "" });
                Checkbox::new(SharedString::from(format!("versus-{model}"))).w_full().py(px(2.)).checked(on).disabled(!on && count >= MOST).accessibility_label(label).child(words).on_click(cx.listener(move |this, _, _, cx| this.versus_pick(&model, cx)))
            }).collect();
            let more = (more > 0).then(|| small().pl(px(24.)).py(px(3.)).child(format!("{more} more, found by a search")));
            Some(col().child(head).children(rows).children(more))
        }).collect();
        let none = accounts.is_empty().then(|| {
            let why = if !words.is_empty() { "No model like this." } else if !form.pictures.is_empty() { "None of your models takes pictures." } else { "There is no other model. Sign in to one on the Providers page." };
            small().py_3().child(why)
        });
        col().children(accounts).children(none)
    }
}

#[cfg(test)]
mod tests {
    use super::{comes_back, shown, typed};
    use crate::hub::Model;
    use serde_json::json;

    #[test]
    fn a_typed_question_comes_back_unless_the_box_has_another() {
        assert_eq!([typed("Why?", ""), typed("Why not?", "Why?"), typed("Why?\n", "Why?"), typed(" ", "Why?")], [true, true, false, false]);
        assert_eq!([comes_back("Why?", "Why?"), comes_back("Why?", ""), comes_back("", ""), comes_back("Why?", "How?"), comes_back("", "How?")], [true, true, true, false, false]);
    }

    #[test]
    fn a_long_list_starts_with_what_matters() {
        let models: Vec<Model> = (0..9).map(|i| serde_json::from_value(json!({ "id": format!("gpt-{i}"), "name": format!("Number {i}") })).unwrap()).collect();
        let ids = |picked: &[&str], words: &str| {
            let (all, more) = shown("a", "gpt-5", models.iter(), &picked.iter().map(|p| p.to_string()).collect::<Vec<_>>(), words);
            (all.iter().map(|m| m.id.clone()).collect::<Vec<_>>().join(" "), more)
        };
        assert_eq!(ids(&[], ""), ("gpt-5 gpt-0 gpt-1".into(), 6));
        assert_eq!(ids(&["a/gpt-8", "b/gpt-7"], ""), ("gpt-8 gpt-5 gpt-0".into(), 6));
        assert_eq!(ids(&["a/gpt-1", "a/gpt-2", "a/gpt-3", "a/gpt-4"], "").0, "gpt-1 gpt-2 gpt-3 gpt-4");
        assert_eq!(ids(&[], "number 7"), ("gpt-7".into(), 0));
    }
}
