//! How full a chat is, and what makes room in it: old tool output goes, or a summary takes the place of its beginning.

use super::from_phone::{APART, NO_OMP};
use super::Switched;
use crate::check::{Paid, provider};
use crate::dialog::{body, foot, once, wrong};
use crate::features::{BARE, Event, Feature};
use crate::look::*;
use crate::{Page, Luma, apikeys};
use futures::channel::oneshot;
use futures::future::OptionFuture;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::prelude::*;
use gpui_kit::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

pub const FEATURE: Feature = Feature {
    id: "fill",
    news: Some(Luma::fill_news),
    deeds: &[("compact", "Compact this chat now", "", Luma::fill_compact), ("clear-out", "Clear old tool output out of this chat", "", Luma::fill_key)],
    dialog: Some((Luma::fill_form, Luma::fill_close)),
    ..BARE
};

/// OMP never sums up the newest 20,000 tokens.
const SHORT: &str = "This chat is still too short to compact. Its newest part, about 15,000 words, always stays as it is.";
/// What is typed to compact a chat, with what has to stay behind it.
pub const TYPED: &str = "/compact";
const SUMS: &str = "The model writes a summary of its beginning, and then knows only that of it. You still see everything.";

/// From here on a chat gets slow and forgetful.
const FULL: f32 = 70.;
const CLEARS: &str = "What commands and files gave back goes. So do older thinking, long blocks of code, and long texts between tags, such as skills or rules, also yours. Other words stay, and the model can look up most of what went.";
/// The provider keeps what it has read for a while, and that is cheaper than reading it anew.
const COSTS: &str = "Your next message costs more once, because the model reads the chat anew.";

const STAYS: &str = "What has to stay in the summary";
/// Letters in a wish for a summary.
const WISH: usize = 500;

/// What makes room in a chat now, if Luma asked for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Making {
    Clears,
    Shortens,
}

#[derive(Default)]
pub struct Fill {
    /// The chats out of which OMP cleared something, until that is told.
    cleared: HashSet<String>,
    form: Option<Form>,
    /// What was written last about what has to stay, by chat.
    wishes: HashMap<String, String>,
}

/// The question what has to stay in the summary of a chat.
struct Form {
    chat: String,
    input: Entity<InputState>,
    wrong: Option<String>,
    _typing: Subscription,
}

/// Whether OMP says with this that it cleared something out of a chat because it was told to. It says so before it answers,
/// and nothing if there was nothing to clear out.
fn cleared(raw: &Value) -> bool {
    let (message, about) = (&raw["message"], &raw["message"]["details"]);
    raw["type"] == "message_start" && message["customType"] == "idle-compaction-marker" && about["method"] == "shake" && about["trigger"] == "shake"
}

/// How OMP is asked for a summary. GPT's own way to shorten a chat takes no wishes and does not say so. A handoff is a
/// summary in words, by the chat's model as well and in the same chat, and it takes one.
fn way(wish: &str) -> Value {
    if wish.is_empty() { json!({ "type": "compact" }) } else { json!({ "type": "handoff", "customInstructions": wish }) }
}

/// What the person or a phone wrote, as one line.
pub(super) fn fill_wish(text: &str) -> Result<String, String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > WISH { Err(format!("This is too long. {WISH} letters at most.")) } else { Ok(line) }
}

/// The wish behind `/compact`, if that is what was typed.
pub(super) fn fill_typed(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix(TYPED)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

#[derive(Debug, PartialEq)]
enum Went {
    Well,
    Nothing,
    /// With what the person can do about it.
    Not(&'static str),
    Badly(String),
}

/// How it went, by what OMP answered.
fn went(making: Making, answer: &Value) -> Went {
    let why = answer["error"].as_str().unwrap_or_default();
    match () {
        // It says when it did something by itself. If it does not know the command, the model got it as a message.
        _ if making == Making::Clears && answer["success"] == true && answer["data"]["agentInvoked"] != false => Went::Badly("This OMP does not know how.".into()),
        _ if answer["success"] == true => Went::Well,
        _ if why.contains("Nothing to compact") || why.contains("Already compacted") => Went::Nothing,
        _ if why.contains("Handoff input does not fit") => Went::Not("The chat is too full for that. Clear out old tool output first, or leave the line empty."),
        _ if why.contains("Handoff generation produced") => Went::Not("The model wrote no summary that can be used, or refused to. Nothing changed in the chat."),
        _ => Went::Badly(apikeys::plain(why)),
    }
}

/// What the person hears of it. How full the chat `was` and `is` comes in percent, and `freed` says that something was
/// cleared out. Without an answer OMP is gone. How full it is now is a guess of OMP, until the model has read it.
fn said(making: Making, was: Option<f32>, is: Option<f32>, went: Option<Went>, freed: bool) -> Result<String, String> {
    let less = was.zip(is).map(|(was, is)| (was.round() as u32, is.round() as u32));
    let words = match (making, went) {
        (Making::Clears, None) => return Err("OMP ended before the chat was cleared out.".into()),
        (Making::Shortens, None) => return Err("OMP ended before the chat was shorter.".into()),
        (_, Some(Went::Not(why))) => return Err(why.into()),
        (Making::Clears, Some(Went::Badly(why))) => return Err(format!("The old tool output could not be cleared out. {why}")),
        (Making::Shortens, Some(Went::Badly(why))) => return Err(format!("The chat could not be compacted. {why}")),
        (Making::Shortens, Some(Went::Nothing)) => SHORT.into(),
        (Making::Clears, Some(_)) if !freed => "There is no old tool output to clear out yet.".into(),
        (Making::Clears, _) => match less {
            // The number ends there, however much more there is.
            Some((_, 100)) => "The old tool output is cleared out, but the chat is still full. Compact it too, or start a new chat.".into(),
            Some((was, is)) if is < was => format!("The chat was {was}% full and is about {is}% full now. The model reads it anew with your next message."),
            Some((_, is)) => format!("Only a little could go. The chat is still {is}% full."),
            None => "The old tool output is cleared out. The model reads the chat anew with your next message.".into(),
        },
        (Making::Shortens, _) => match less {
            Some((was, is)) if is < was => format!("The chat was {was}% full and is about {is}% full now. The model keeps a summary of its beginning."),
            _ => "The chat is shorter now. The model keeps a summary of what is gone.".into(),
        },
    };
    Ok(words)
}

/// What is said when the person stopped it. Clearing out takes OMP a moment, so it may have been done.
pub(super) fn stopped(making: Option<Making>) -> &'static str {
    match making {
        Some(Making::Clears) => "Clearing out was stopped. The old tool output may be gone already.",
        _ => "Compacting was stopped. The chat is as it was.",
    }
}

impl Luma {
    fn fill_news(&mut self, event: &Event, _: &mut Window, _: &mut Context<Self>) {
        match event {
            Event::Frame { chat, raw } if cleared(raw) => _ = self.parts.fill.cleared.insert(chat.to_string()),
            _ => {}
        }
    }

    /// From Ctrl+K, where nothing shows whether it can be done now.
    fn fill_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Chat && !self.beside() {
            self.go(Page::Chat, window, cx);
        }
        let id = self.current.clone();
        if let Err(why) = self.fill_ready(&id) {
            return self.say(why, window, cx);
        }
        let costs = self.model_of(self.chat()).is_some_and(|m| self.fill_costs(&m));
        let text = if costs { format!("{CLEARS} {COSTS}") } else { CLEARS.into() };
        self.confirm("Clear out old tool output?", text, "Clear out", move |this, window, cx| this.fill_clear(&id, false, window, cx), cx);
    }

    /// From Ctrl+K.
    fn fill_compact(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Chat && !self.beside() {
            self.go(Page::Chat, window, cx);
        }
        let id = self.current.clone();
        if let Err(why) = self.fill_ready(&id) {
            return self.say(why, window, cx);
        }
        // What costs money is said before.
        let costs = self.model_of(self.chat()).is_some_and(|m| !self.fill_cost(&m).is_empty());
        if costs { self.fill_ask_wish(window, cx) } else { self.fill_shorten(&id, "", false, window, cx) }
    }

    /// Does what was typed after `/compact`. True if it began.
    pub(super) fn fill_by_word(&mut self, wish: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let id = self.current.clone();
        match fill_wish(wish).and_then(|wish| self.fill_ready(&id).map(|()| wish)) {
            Ok(wish) if wish.is_empty() => self.fill_compact(window, cx),
            Ok(wish) => self.fill_shorten(&id, &wish, false, window, cx),
            Err(why) => {
                self.say(why, window, cx);
                return false;
            }
        }
        true
    }

    /// Whether room can be made in a chat now, or why not.
    pub(super) fn fill_ready(&self, id: &str) -> Result<(), String> {
        let chat = self.shown_chat(id)?;
        self.at_rest(chat)?;
        match () {
            _ if chat.messages.is_empty() => Err("There is nothing in this chat yet.".into()),
            _ if chat.apart() => Err(APART.into()),
            _ if chat.link.is_none() => Err(NO_OMP.into()),
            _ => Ok(()),
        }
    }

    /// Has OMP take old tool output out of what the model gets. No model is asked for that, and all of it stays on screen.
    /// When a `phone` asked for it, only the chat says how it went.
    pub(super) fn fill_clear(&mut self, id: &str, phone: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.fill_ready(id).is_ok() {
            self.fill_do(id, Making::Clears, json!({ "type": "prompt", "message": "/shake" }), None, phone, window, cx);
        }
    }

    /// Has OMP write a summary in place of a chat's beginning. A `wish` says what has to stay in it.
    pub(super) fn fill_shorten(&mut self, id: &str, wish: &str, phone: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.fill_ready(id).is_err() {
            return;
        }
        // The summary comes from the model that the chat has now, which may not be the one that answered last.
        let model = self.model_of(self.chats.iter().find(|c| c.known.id == id)).ok_or_else(|| self.no_model().to_string());
        match model.and_then(|m| self.switch(id, &m, window, cx)) {
            Ok(switched) => self.fill_do(id, Making::Shortens, way(wish), Some(switched), phone, window, cx),
            Err(why) => self.report(id, phone, Err(why), window, cx),
        }
    }

    /// Asks the OMP that a chat had when this began, if it is still that one.
    fn fill_ask(&mut self, id: &str, run: usize, ask: Value) -> Option<oneshot::Receiver<Value>> {
        Some(self.chat_mut(id).filter(|c| c.run == run)?.link.as_ref()?.call(ask).1)
    }

    /// Has OMP make room, and says how much of it there is then. Until that is known, nothing else goes into the chat.
    #[allow(clippy::too_many_arguments)]
    fn fill_do(&mut self, id: &str, making: Making, ask: Value, switched: Option<Switched>, phone: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.fill.cleared.remove(id);
        let Some(chat) = self.chat_mut(id) else { return };
        (chat.shortening, chat.making) = (true, Some(making));
        chat.notice.clear();
        let (id, run, was) = (id.to_string(), chat.run, chat.full);
        cx.spawn_in(window, async move |this, cx| {
            let went = match OptionFuture::from(switched).await.flatten() {
                Some(why) => Some(Went::Badly(apikeys::plain(&why))),
                None => {
                    let answer = this.update(cx, |this, _| this.fill_ask(&id, run, ask)).ok().flatten();
                    OptionFuture::from(answer).await.and_then(Result::ok).as_ref().map(|answer| went(making, answer))
                }
            };
            let state = this.update(cx, |this, _| this.fill_ask(&id, run, json!({ "type": "get_state" }))).ok().flatten();
            let state = OptionFuture::from(state).await.and_then(Result::ok).unwrap_or_default();
            let _ = this.update_in(cx, |this, window, cx| {
                let freed = this.parts.fill.cleared.remove(&id);
                let Some(chat) = this.chat_mut(&id) else { return };
                let (stopped, known) = (chat.run != run, chat.known.clone());
                if freed {
                    // What came along with older messages may be gone too.
                    this.given_back(&known);
                }
                // That it was stopped is said already.
                let Some(chat) = this.chat_mut(&id).filter(|_| !stopped) else { return };
                (chat.shortening, chat.making) = (false, None);
                let is = this.mind_is(&id, &state, cx);
                let said = said(making, was, is, went, freed);
                this.report(&id, phone, said.as_deref().map_err(Clone::clone), window, cx);
                this.send_waiting(&id, window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Whether the next message to this model costs more when it has to read the chat anew.
    pub(super) fn fill_costs(&self, model: &str) -> bool {
        match self.how_paid(model) {
            Paid::ByUse => true,
            Paid::Unknown => self.state.snapshot.may_cost(provider(model).unwrap_or(model)),
            _ => false,
        }
    }

    /// What there is to know about the price of a summary by this model, and nothing if a plan covers it.
    pub(super) fn fill_cost(&self, model: &str) -> &'static str {
        match self.how_paid(model) {
            Paid::ByUse => "This model is paid by use (API key). The summary costs about as much as one more message in this chat.",
            Paid::Unknown if self.state.snapshot.may_cost(provider(model).unwrap_or(model)) => "Luma cannot tell how this model is paid, so the summary may cost money.",
            _ => "",
        }
    }

    /// Asks what has to stay in the summary of the chat on screen.
    fn fill_ask_wish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.current.clone();
        let was = self.parts.fill.wishes.get(&chat).cloned().unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("All addresses and names, and what we ruled out").default_value(was));
        input.update(cx, |input, cx| {
            // Behind what was written the last time.
            let end = input.value().len();
            input.set_selected_range(end..end, cx);
            input.focus(window, cx);
        });
        let _typing = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let fill = &mut this.parts.fill;
                let Some(form) = &mut fill.form else { return };
                form.wrong = None;
                fill.wishes.insert(form.chat.clone(), input.read(cx).value().to_string());
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.fill_wished(window, cx),
            _ => {}
        });
        self.parts.fill.form = Some(Form { chat, input, wrong: None, _typing });
        cx.notify();
    }

    fn fill_wished(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.parts.fill.form else { return };
        let (id, wish) = (form.chat.clone(), fill_wish(&form.input.read(cx).value()));
        match wish.and_then(|wish| self.fill_ready(&id).map(|()| wish)) {
            Ok(wish) => {
                self.fill_close();
                self.fill_shorten(&id, &wish, false, window, cx);
            }
            Err(why) => _ = self.parts.fill.form.as_mut().map(|form| form.wrong = Some(why)),
        }
        cx.notify();
    }

    fn fill_close(&mut self) {
        self.parts.fill.form = None;
    }

    fn fill_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.parts.fill.form.as_ref()?;
        let cost = self.model_of(self.chats.iter().find(|c| c.known.id == form.chat)).map_or("", |m| self.fill_cost(&m));
        let text = body("shorten")
            .child(field(STAYS, Input::new(&form.input).aria_label(STAYS)))
            .child(small().child("You can leave this empty. It is a wish and no promise: ask for an address before you rely on it. The summary is kept in the project's Vault too, so name no passwords."))
            .when(!cost.is_empty(), |d| d.child(small().text_color(rgb(WAIT)).child(cost)));
        let go = button("shorten-go", "Compact").primary().on_click(once(cx, |this, window, cx| this.fill_wished(window, cx)));
        let foot = foot().flex_wrap().justify_end().children(wrong(form.wrong.clone())).child(self.cancel("Cancel", cx)).child(go);
        Some(self.modal(460., "Compact this chat", SUMS, text, foot, cx))
    }

    /// How full the chat is; a click offers to make room.
    pub(super) fn fill_ring(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let chat = self.chat()?;
        if chat.messages.is_empty() || chat.apart() {
            return None;
        }
        // OMP does not know it for every model.
        let full = chat.full;
        let level = full.map_or("The model reads all of this chat each time".into(), |full| format!("This chat is {full:.0}% full"));
        let tip = format!("{level}. Click to compact it.");
        let (busy, view) = (chat.running() || chat.shortening || chat.link.is_none() || self.in_swarm(chat), cx.entity());
        let costs = self.model_of(Some(chat)).is_some_and(|m| self.fill_costs(&m));
        let list = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            let level = level.clone();
            let about = move |_: &mut Window, _: &mut App| col().w(px(270.)).py_1().child(level.clone()).child(small().child("A full chat gets slower and forgets details."));
            let line = |name: &'static str, about: String| PopupMenuItem::element(move |_, _| col().w(px(270.)).py_1().child(name).child(small().child(about.clone()))).accessibility_label(name).disabled(busy);
            let (one, two, three, four) = (view.clone(), view.clone(), view.clone(), view.clone());
            menu.item(PopupMenuItem::element(about).disabled(true))
                .separator()
                .item(line("Compact now", SUMS.into()).on_click(move |_, window, cx| four.update(cx, |this, cx| this.fill_compact(window, cx))))
                .item(line("Compact, but keep…", "The same, and you say what has to stay in the summary.".into()).on_click(move |_, window, cx| two.update(cx, |this, cx| this.fill_ask_wish(window, cx))))
                .item(line("Clear out old tool output", if costs { format!("{CLEARS} {COSTS}") } else { CLEARS.into() }).on_click(move |_, window, cx| one.update(cx, |this, cx| {
                    let id = this.current.clone();
                    this.fill_clear(&id, false, window, cx);
                })))
                .item(PopupMenuItem::new("New chat").on_click(move |_, window, cx| three.update(cx, |this, cx| this.new_chat(window, cx))))
        };
        let color = if full.is_some_and(|full| full >= FULL) { WAIT } else { SOFT };
        let ring = ProgressCircle::new("fill").value(full.unwrap_or_default().max(3.)).color(rgb(color)).with_size(px(14.));
        Some(Button::new("full").ghost().small().tooltip(tip).accessibility_label("How full the chat is").child(row().gap(px(5.)).child(ring).when(!Room::now().tight(), |d| d.child(small().text_size(px(11.5)).text_color(rgb(color)).child("Compact")))).dropdown_menu(list))
    }

    pub(super) fn shortening_line(&self) -> Option<AnyElement> {
        let chat = self.chat().filter(|c| c.shortening)?;
        let words = match chat.making {
            Some(Making::Clears) => "Clearing out old tool output.",
            _ => "Compacting the chat. The model writes a summary of its beginning.",
        };
        Some(row().w_full().h(px(28.)).gap_2().child(Spinner::new().small()).child(small().child(words)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::Making::{Clears, Shortens};
    use super::{SHORT, WISH, Went, cleared, fill_typed, fill_wish, said, stopped, way, went};
    use crate::chat::Chat;
    use serde_json::json;

    #[test]
    fn an_answer_says_how_it_went() {
        let failed = |why: &str| went(Shortens, &json!({ "success": false, "error": why }));
        let done = json!({ "success": true, "data": { "agentInvoked": false } });
        assert_eq!((went(Clears, &done), went(Shortens, &done), went(Shortens, &json!({ "success": true }))), (Went::Well, Went::Well, Went::Well));
        assert_eq!([failed("Nothing to compact (session too small)"), failed("Already compacted")], [Went::Nothing, Went::Nothing]);
        // That is no reason to say that nothing is left to do.
        assert_eq!(failed("Compaction already in progress"), Went::Badly("Compaction already in progress".into()));
        assert!(matches!(failed("400 The context window is too small for this request"), Went::Badly(_)));
        assert_eq!(went(Shortens, &json!({ "error": "no such model" })), Went::Badly("no such model".into()));
        // A model got it, or may have got it.
        assert!([json!({ "success": true, "data": { "agentInvoked": true } }), json!({ "success": true })].iter().all(|answer| matches!(went(Clears, answer), Went::Badly(_))));
        let not = |why: &str| said(Shortens, Some(95.), Some(95.), Some(failed(why)), false).unwrap_err();
        assert!(not("Handoff input does not fit the model's context window").starts_with("The chat is too full for that."));
        assert!(not("Handoff generation produced an unusable response").starts_with("The model wrote no summary that can be used, or refused to."));
    }

    #[test]
    fn a_chat_is_compacted_by_a_word() {
        assert_eq!([" /compact ", "/compact keep all  names", "/compact\nnames"].map(fill_typed), [Some(""), Some("keep all  names"), Some("names")]);
        assert_eq!(["/compacts", "compact", "say /compact", "/comp"].map(fill_typed), [None; 4]);
    }

    #[test]
    fn a_wish_goes_where_it_is_heard() {
        assert_eq!(way(""), json!({ "type": "compact" }));
        assert_eq!(way("all addresses"), json!({ "type": "handoff", "customInstructions": "all addresses" }));
        assert_eq!(fill_wish(" /remote  all\r\naddresses\t"), Ok("/remote all addresses".into()));
        assert_eq!(fill_wish(" \n "), Ok(String::new()));
        let long = "ä".repeat(WISH);
        assert_eq!(fill_wish(&long), Ok(long.clone()));
        assert_eq!(fill_wish(&format!("{long}ä")), Err("This is too long. 500 letters at most.".into()));
    }

    #[test]
    fn only_clearing_that_was_asked_for_counts() {
        let marker = |method: &str, trigger: &str| json!({ "type": "message_start", "message": { "role": "custom", "customType": "idle-compaction-marker", "details": { "method": method, "trigger": trigger, "tokensBefore": 33429, "tokensFreed": 17666 } } });
        assert!(cleared(&marker("shake", "shake")));
        // OMP does the same by itself, and shows a summary this way.
        assert!(!cleared(&marker("soft", "shake")) && !cleared(&marker("shake", "idle")));
        assert!(!cleared(&json!({ "type": "message_start", "message": { "role": "user", "content": "idle-compaction-marker" } })));
        assert!(!cleared(&json!({ "type": "response", "success": true })));
    }

    #[test]
    fn it_says_how_much_room_there_is() {
        let ok = |making, was, is, freed| said(making, was, is, Some(Went::Well), freed).unwrap();
        assert_eq!(ok(Clears, Some(85.4), Some(31.), true), "The chat was 85% full and is about 31% full now. The model reads it anew with your next message.");
        assert_eq!(ok(Clears, Some(85.4), Some(85.1), true), "Only a little could go. The chat is still 85% full.");
        assert!(ok(Clears, Some(100.), Some(100.), true).starts_with("The old tool output is cleared out, but the chat is still full."));
        assert_eq!(ok(Clears, None, Some(31.), true), "The old tool output is cleared out. The model reads the chat anew with your next message.");
        assert_eq!(ok(Clears, Some(85.), Some(85.), false), "There is no old tool output to clear out yet.");
        assert_eq!(ok(Shortens, Some(85.), Some(22.), false), "The chat was 85% full and is about 22% full now. The model keeps a summary of its beginning.");
        for (was, is) in [(None, None), (Some(85.), None), (Some(20.), Some(21.))] {
            assert_eq!(ok(Shortens, was, is, false), "The chat is shorter now. The model keeps a summary of what is gone.");
        }
        assert_eq!(said(Shortens, Some(3.), Some(3.), Some(Went::Nothing), false), Ok(SHORT.into()));
    }

    #[test]
    fn it_says_what_went_wrong() {
        let why = |making, went| said(making, Some(85.), None, went, false).unwrap_err();
        assert_eq!(why(Clears, Some(Went::Badly("No room on the disk.".into()))), "The old tool output could not be cleared out. No room on the disk.");
        assert_eq!(why(Shortens, Some(Went::Badly("no such model".into()))), "The chat could not be compacted. no such model");
        assert_eq!([why(Clears, None), why(Shortens, None)], ["OMP ended before the chat was cleared out.", "OMP ended before the chat was shorter."]);
        assert!(stopped(Some(Clears)).starts_with("Clearing out was stopped.") && stopped(None).starts_with("Compacting was stopped."));
    }

    #[test]
    fn a_chat_is_at_rest_only_when_the_new_number_is_there() {
        let mut chat = Chat { shortening: true, making: Some(Clears), ..Default::default() };
        chat.shortened();
        assert!(chat.shortening());
        // OMP does it by itself too, and then that is all.
        chat.making = None;
        chat.shortened();
        assert!(!chat.shortening());
    }
}
