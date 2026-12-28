//! Words of a chat that the next message answers. They stand in the message as Markdown quotes, so OMP, the history and the phone need nothing new.

use super::WIDTH;
use crate::features::{BARE, Feature};
use crate::look::*;
use crate::layers::list_open;
use crate::menu::{Aim, Rows};
use crate::{Page, Luma};
use gpui_kit::base::{ElementExt as _, TextSelection};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

pub const FEATURE: Feature = Feature {
    id: "quote",
    deeds: &[("reply", "Reply to highlighted words", "ctrl-shift-r", Luma::reply_to_picked)],
    ..BARE
};

/// A model has the whole chat, so a quote only has to show which words are meant.
const LONGEST: usize = 2000;
/// How much of the end stays of a longer one.
const ENDING: usize = 400;
/// This many fit in a message from the phone, which has a limit.
const MOST: usize = 8;

/// Words the next message answers, and what the person says to them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quote {
    pub text: String,
    pub reply: String,
}

#[derive(Debug, PartialEq)]
pub enum Part {
    Quote(String),
    Own(String),
}

/// Highlighted words as a quote takes them. The middle of long ones is left out.
fn quoted(words: &str) -> String {
    let words = words.trim().lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
    let all: Vec<char> = words.chars().collect();
    if all.len() <= LONGEST {
        return words;
    }
    let part = |part: &[char]| part.iter().collect::<String>();
    format!("{}\n[…]\n{}", part(&all[..LONGEST - ENDING]).trim_end(), part(&all[all.len() - ENDING..]).trim_start())
}

/// The message a model gets: each quote with the reply under it, then the rest.
pub fn pack(quotes: &[Quote], text: &str) -> String {
    let marked = |q: &Quote| q.text.lines().map(|l| if l.is_empty() { ">".into() } else { format!("> {l}") }).collect::<Vec<_>>().join("\n");
    let parts = quotes.iter().flat_map(|q| [marked(q), q.reply.trim().to_string()]).chain([text.trim().to_string()]);
    parts.filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// A message in its parts. The phone page has the same rules in quote.js.
pub fn split(text: &str) -> Vec<Part> {
    let (mut parts, mut code) = (Vec::<Part>::new(), false);
    for line in text.lines() {
        let quote = line.strip_prefix("> ").or((line == ">").then_some("")).filter(|_| !code);
        if quote.is_none() && line.trim_start().starts_with("```") {
            code = !code;
        }
        match (quote, parts.last_mut()) {
            (Some(quote), Some(Part::Quote(all))) => *all += &format!("\n{quote}"),
            (None, Some(Part::Own(all))) => *all += &format!("\n{line}"),
            (Some(quote), _) => parts.push(Part::Quote(quote.into())),
            (None, _) => parts.push(Part::Own(line.into())),
        }
    }
    let trimmed = parts.into_iter().map(|p| match p {
        Part::Quote(t) => Part::Quote(t.trim_matches('\n').into()),
        Part::Own(t) => Part::Own(t.trim_matches('\n').trim_end().into()),
    });
    trimmed.filter(|p| !matches!(p, Part::Quote(t) | Part::Own(t) if t.trim().is_empty())).collect()
}

/// The quotes a message starts with and the rest of it, to be written anew. What was not made by `pack` stays as it is.
pub fn unpack(text: &str) -> (Vec<Quote>, String) {
    let (mut quotes, mut rest) = (Vec::<Quote>::new(), String::new());
    for part in split(text) {
        match (part, quotes.last_mut()) {
            (Part::Quote(text), last) => {
                if let Some(last) = last {
                    last.reply = std::mem::take(&mut rest);
                }
                quotes.push(Quote { text, reply: String::new() });
            }
            (Part::Own(text), _) => rest = text,
        }
    }
    if pack(&quotes, &rest) == text.trim() { (quotes, rest) } else { (vec![], text.into()) }
}

/// What the person says in a message, without the words it answers.
pub fn own(text: &str) -> String {
    let (quotes, own): (Vec<_>, Vec<_>) = split(text).into_iter().partition(|p| matches!(p, Part::Quote(_)));
    let all = if own.is_empty() { quotes } else { own };
    all.into_iter().map(|p| match p { Part::Quote(t) | Part::Own(t) => t }).collect::<Vec<_>>().join("\n\n")
}

/// Highlighted words, and where the pointer let go of them.
#[derive(Clone)]
struct Picked {
    words: String,
    at: Point<Pixels>,
    /// There is more room above that place than under it.
    above: bool,
}

/// What lies over the page while words are being quoted.
pub struct Quoting {
    /// Where the pointer went down on the messages. A press elsewhere highlights nothing to reply to.
    from: Option<Point<Pixels>>,
    /// Finds out what is highlighted once the pointer is up.
    looking: Option<Task<()>>,
    /// With where the messages stood, because the buttons do not move along with them.
    picked: Option<(Picked, ListOffset)>,
    /// The card with the reply, and which quote over the box it changes.
    card: Option<(Picked, Option<usize>)>,
    reply: Entity<TextareaState>,
    /// Where the messages are in the window.
    area: Rc<Cell<Bounds<Pixels>>>,
    _typing: Subscription,
}

impl Quoting {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let reply = cx.new(|cx| TextareaState::new(window, cx).placeholder("Your reply").auto_grow(1, 6).submit_on_enter(true));
        let _typing = cx.subscribe_in(&reply, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = event {
                this.settle_quote(window, cx);
            }
        });
        Self { from: None, looking: None, picked: None, card: None, reply, area: Default::default(), _typing }
    }
}

impl Luma {
    /// The messages, in which highlighted words can be replied to.
    pub(super) fn quotable(&self, messages: impl IntoElement, cx: &mut Context<Self>) -> AnyElement {
        let up = cx.listener(|this, e: &MouseUpEvent, window, cx| this.highlighted(e.position, window, cx));
        let up_elsewhere = cx.listener(|this, e: &MouseUpEvent, window, cx| this.highlighted(e.position, window, cx));
        let area = self.parts.quoting.area.clone();
        div()
            .id("said")
            .size_full()
            .on_prepaint(move |bounds, _, _| area.set(bounds))
            .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, _, _| {
                if e.button == MouseButton::Left {
                    (this.parts.quoting.from, this.parts.quoting.looking) = (Some(e.position), None);
                }
            }))
            // After the answer under the pointer had its say, whose lines come below these.
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| {
                let words = this.picked_words(window, cx);
                this.parts.quoting.picked = None;
                if !words.is_empty() {
                    this.aim = Some(Aim::Words(words, e.position, this.aim.take().map(Box::new)));
                }
            }))
            .capture_any_mouse_up(up)
            .on_mouse_up_out(MouseButton::Left, up_elsewhere)
            .child(messages)
            .contain_text_selection("said-words")
            .into_any_element()
    }

    /// Page Up, Page Down, Ctrl+Home and Ctrl+End move the messages, unless a text or a list has a use for them. True if so.
    pub fn leaf(&mut self, chord: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(way) = leaf_of(chord) else { return false };
        let writes = self.input.focus_handle(cx).is_focused(window);
        let free = self.focus.is_focused(window) || window.focused(cx).is_none() || window.context_stack().iter().any(|c| c.contains("TextView"));
        let short = writes && !self.input.read(cx).value().contains('\n') && !self.offers(window, cx);
        let here = self.page == Page::Chat && !self.covered() && !self.quoting_open() && self.chat().is_some_and(|c| !c.messages.is_empty());
        if !here || !(free || short) || list_open(window) {
            return false;
        }
        match way {
            Leaf::First => _ = self.scroller.update(cx, |s, cx| s.scroll_to_item(0, cx)),
            Leaf::Last => self.scroller.update(cx, |s, cx| s.scroll_to_end(cx)),
            // The list of the kit moves only for a wheel. Not while a key is being handled.
            Leaf::By(pages) => {
                let area = self.parts.quoting.area.get();
                let delta = ScrollDelta::Pixels(point(px(0.), area.size.height * pages));
                window.defer(cx, move |window, cx| {
                    window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: area.center(), delta, ..Default::default() }), cx);
                });
            }
        }
        cx.notify();
        true
    }

    /// The pointer was let go of. The words are not there at once: a double click highlights its word only when that is painted,
    /// and an answer that grows has none to give whenever the kit is just reading it anew. So the longest of some looks counts.
    fn highlighted(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.parts.quoting.from.take() else { return };
        cx.notify();
        self.parts.quoting.looking = Some(cx.spawn_in(window, async move |this, cx| {
            let mut words = String::new();
            for look in 1..40 {
                cx.background_executor().timer(Duration::from_millis(25)).await;
                let now = this.update_in(cx, |this, window, cx| (TextSelection::selected_text(window, cx), TextSelection::has_selection(window, cx), this.chat().is_some_and(|c| c.running())));
                let Ok((now, any, grows)) = now else { return };
                if now.len() > words.len() {
                    words = now;
                }
                if look > 2 && (!any || !grows) || look > 8 && !words.is_empty() {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                let words = quoted(&words);
                if !words.is_empty() && this.parts.quoting.card.is_none() {
                    this.parts.quoting.picked = Some((Picked { words, at, above: at.y < from.y + px(12.) }, this.scroller.read(cx).logical_scroll_top()));
                    cx.notify();
                }
            });
        }));
    }

    /// What is highlighted now.
    fn picked_words(&self, window: &mut Window, cx: &mut Context<Self>) -> String {
        match &self.parts.quoting.picked {
            Some((picked, _)) => picked.words.clone(),
            None => quoted(&TextSelection::selected_text(window, cx)),
        }
    }

    /// Replies to what is highlighted, by the keyboard.
    fn reply_to_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Chat && !self.beside() {
            return;
        }
        if self.parts.quoting.card.is_some() {
            return self.parts.quoting.reply.update(cx, |input, cx| input.focus(window, cx));
        }
        let words = self.picked_words(window, cx);
        if words.is_empty() {
            return self.say("Highlight something in the chat first.", window, cx);
        }
        let size = window.viewport_size();
        let picked = self.parts.quoting.picked.take().map_or(Picked { words, at: point(size.width / 2., size.height / 2.), above: true }, |p| p.0);
        self.open_quote(picked, None, window, cx);
    }

    /// Opens the card in which the reply to a quote is written.
    fn open_quote(&mut self, picked: Picked, place: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_quote(window, cx);
        let quotes = self.chat().map(|c| c.draft.quotes.as_slice()).unwrap_or_default();
        if place.is_none() && quotes.len() >= MOST {
            return self.fail(format!("A message takes up to {MOST} quotes."), window, cx);
        }
        let reply = place.and_then(|i| quotes.get(i)).map(|q| q.reply.clone()).unwrap_or_default();
        self.parts.quoting.reply.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.insert(reply, window, cx);
            input.focus(window, cx);
        });
        self.parts.quoting.picked = None;
        self.parts.quoting.card = Some((picked, place));
        cx.notify();
    }

    /// Puts highlighted words over the box as they are.
    pub(super) fn quote(&mut self, words: String, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_quote(window, cx);
        self.parts.quoting.picked = None;
        TextSelection::clear(window, cx);
        let id = self.current.clone();
        match self.chat_mut(&id) {
            Some(chat) if chat.draft.quotes.len() >= MOST => self.fail(format!("A message takes up to {MOST} quotes."), window, cx),
            Some(chat) => chat.draft.quotes.push(Quote { text: words, reply: String::new() }),
            None => {}
        }
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Closes the card and puts what is in it over the box. Says whether there was one.
    fn put_quote(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((picked, place)) = self.parts.quoting.card.take() else { return false };
        let (id, reply) = (self.current.clone(), self.parts.quoting.reply.read(cx).value().trim().to_string());
        if let Some(chat) = self.chat_mut(&id) {
            match place {
                Some(i) => chat.draft.quotes.get_mut(i).into_iter().for_each(|q| q.reply = reply.clone()),
                None => chat.draft.quotes.push(Quote { text: picked.words, reply }),
            }
        }
        cx.notify();
        true
    }

    /// The same, and the keyboard goes back to the box.
    pub(super) fn settle_quote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.put_quote(cx) {
            TextSelection::clear(window, cx);
            self.input.update(cx, |input, cx| input.focus(window, cx));
        }
    }

    /// Another chat or page takes the place: what was written is kept, and the rest goes.
    pub(super) fn put_quoting_away(&mut self, cx: &mut Context<Self>) {
        if self.quoting_reply(cx) {
            self.put_quote(cx);
        }
        self.drop_quote(cx);
    }

    /// Something was written in the card.
    pub(super) fn quoting_reply(&self, cx: &App) -> bool {
        self.parts.quoting.card.as_ref().is_some_and(|(_, place)| place.is_some()) || self.parts.quoting.card.is_some() && !self.parts.quoting.reply.read(cx).value().trim().is_empty()
    }

    /// What is written in the card now, and which quote over the box it changes.
    pub(super) fn quoting_now(&self, cx: &App) -> Option<(Option<usize>, Quote)> {
        let (picked, place) = self.parts.quoting.card.as_ref().filter(|_| self.quoting_reply(cx))?;
        Some((*place, Quote { text: picked.words.clone(), reply: self.parts.quoting.reply.read(cx).value().trim().to_string() }))
    }

    /// Escape: the card or the buttons go, and what was typed there is kept. Says whether there was one.
    pub fn leave_quote(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // The words stay highlighted, to be copied.
        if self.parts.quoting.card.is_some() {
            self.input.update(cx, |input, cx| input.focus(window, cx));
        }
        let open = self.quoting_open();
        // A reply that was typed goes to the row above the box.
        self.put_quoting_away(cx);
        open
    }

    /// Whether the card or the buttons at highlighted words are there.
    pub fn quoting_open(&self) -> bool {
        self.parts.quoting.picked.is_some() || self.parts.quoting.card.is_some()
    }

    /// Closes the card or the buttons without a change. Says whether there was something to close.
    pub(super) fn drop_quote(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.parts.quoting.picked.take().is_some() | self.parts.quoting.card.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    /// The buttons at highlighted words, or the card with the reply. It lies over the page, and under dialogs.
    pub fn quoting(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !(self.page == Page::Chat || self.beside()) {
            self.put_quoting_away(cx);
        }
        let top = self.scroller.read(cx).logical_scroll_top();
        self.parts.quoting.picked.take_if(|(_, was)| *was != top || !TextSelection::has_selection(window, cx));
        let (at, above, inner) = match (&self.parts.quoting.card, &self.parts.quoting.picked) {
            (Some((picked, _)), _) => (picked.at, picked.above, self.quote_card(&picked.words, cx).into_any_element()),
            (None, Some((picked, _))) => (picked.at, picked.above, self.quote_bar(picked, cx).into_any_element()),
            _ => return None,
        };
        // Clear of the line the pointer is on.
        let gap = px(if above { -18. } else { 18. });
        let place = anchored().position(at + point(px(0.), gap)).anchor(if above { Anchor::BottomCenter } else { Anchor::TopCenter }).snap_to_window_with_margin(px(8.));
        Some(place.child(inner).into_any_element())
    }

    fn quote_bar(&self, picked: &Picked, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (reply, quote) = (picked.clone(), picked.words.clone());
        let act = |id: &'static str, label: &'static str, icon: &'static str, about: &'static str| Button::new(id).ghost().small().icon(Icon::empty().path(icon)).label(label).tooltip(about);
        row()
            .id("quote-bar")
            .occlude()
            .keep_text_selection("quote-bar-keeps")
            .p(px(3.))
            .gap(px(2.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(EDGE))
            .bg(rgb(RAISED))
            .shadow_lg()
            .child(act("quote-reply", "Reply", "icons/reply.svg", "Say something to these words").on_click(cx.listener(move |this, _, window, cx| this.open_quote(reply.clone(), None, window, cx))))
            .child(act("quote-only", "Quote", "icons/quote.svg", "Put these words in your next message").on_click(cx.listener(move |this, _, window, cx| this.quote(quote.clone(), window, cx))))
    }

    fn quote_card(&self, words: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let add = Button::new("quote-add").primary().small().rounded(px(13.)).size(px(26.)).icon(Icon::empty().path("icons/arrow-up.svg")).tooltip("Add to the message (Enter)").accessibility_label("Add to the message").on_click(cx.listener(|this, _, window, cx| this.settle_quote(window, cx)));
        col()
            .id("quote-card")
            .occlude()
            .keep_text_selection("quote-card-keeps")
            // Nothing written yet, so a press elsewhere means never mind.
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.parts.quoting.reply.read(cx).value().trim().is_empty() {
                    this.drop_quote(cx);
                }
            }))
            .w(px(340.))
            .p(px(10.))
            .gap_2()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(EDGE))
            .bg(rgb(RAISED))
            .shadow_xl()
            .child(quote_line(words, 4))
            .child(row().items_end().gap_1().child(div().flex_1().min_w_0().child(Textarea::new(&self.parts.quoting.reply).appearance(false))).child(add))
    }

    /// The quotes that go along with the next message, over what is written.
    pub(super) fn quote_rows(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let quotes = &self.chat()?.draft.quotes;
        let one = |(i, q): (usize, &Quote)| {
            let words = q.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let out = Button::new(("quote-out", i)).small().ghost().icon(Icon::new(IconName::Close).xsmall()).tooltip("Take it out").accessibility_label("Take the quote out").on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                // What is being said to another quote stays.
                this.parts.quoting.card.take_if(|(_, place)| *place == Some(i));
                this.settle_quote(window, cx);
                let id = this.current.clone();
                if let Some(chat) = this.chat_mut(&id).filter(|c| i < c.draft.quotes.len()) {
                    chat.draft.quotes.remove(i);
                }
                cx.notify();
            }));
            let text = q.text.clone();
            row()
                .id(("quote-row", i))
                .test_support()
                .aria_label(format!("Quote: {words}"))
                .w_full()
                .flex_none()
                .h(px(30.))
                .pl_2()
                .pr_1()
                .gap_2()
                .rounded(px(7.))
                .bg(rgb(INSET))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(HOVER)))
                .child(Icon::empty().path("icons/reply.svg").xsmall().text_color(rgb(DIM)))
                .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(rgb(SOFT)).child(format!("“{words}”")))
                .children((!q.reply.is_empty()).then(|| small().flex_none().child("With reply")))
                .child(out)
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| this.open_quote(Picked { words: text.clone(), at: e.position(), above: true }, Some(i), window, cx)))
        };
        (!quotes.is_empty()).then(|| col().id("quote-rows").max_w(WIDTH).max_h(px(118.)).overflow_y_scroll().gap_1().pb_2().children(quotes.iter().enumerate().map(one)))
    }

    /// A message of the person's: quotes with a line at their left, and the words, which can be highlighted too.
    pub(super) fn own_words(&self, at: usize, key: &str, text: &str) -> Div {
        let mut places = 0;
        let part = |(i, part): (usize, Part)| match part {
            Part::Quote(words) => quote_line(&words, 4).into_any_element(),
            Part::Own(words) => div().child(self.trail_words(at, &mut places, format!("{key}-own-{i}").into(), words)).into_any_element(),
        };
        col().gap_2().children(split(text).into_iter().enumerate().map(part))
    }

    /// What a right click on highlighted words offers.
    pub fn quote_menu(&self, words: String, at: Point<Pixels>, rows: Rows) -> Rows {
        let (reply, quote) = (Picked { words: words.clone(), at, above: true }, words.clone());
        rows.add("Reply to this…", move |this, window, cx| this.open_quote(reply.clone(), None, window, cx)).add("Quote this", move |this, window, cx| this.quote(quote.clone(), window, cx)).copy("Copy", words)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Leaf {
    /// So many times the height of the messages, up or down like the wheel. A little of the last page stays in sight.
    By(f32),
    First,
    Last,
}

fn leaf_of(chord: &str) -> Option<Leaf> {
    Some(match chord {
        "pageup" => Leaf::By(0.9),
        "pagedown" => Leaf::By(-0.9),
        "ctrl-home" => Leaf::First,
        "ctrl-end" => Leaf::Last,
        _ => return None,
    })
}

/// Quoted words, cut after some lines.
fn quote_line(words: &str, lines: usize) -> Div {
    div().pl(px(10.)).border_l_2().border_color(rgb(DIM)).text_size(px(12.5)).text_color(rgb(SOFT)).child(div().line_clamp(lines).text_ellipsis().child(words.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, Leaf, Part, Quote, leaf_of, own, pack, quoted, split, unpack};

    fn quote(text: &str, reply: &str) -> Quote {
        Quote { text: text.into(), reply: reply.into() }
    }

    #[test]
    fn some_keys_move_the_messages() {
        assert_eq!(["pageup", "pagedown", "ctrl-home", "ctrl-end", "home", "ctrl-pageup"].map(leaf_of), [Some(Leaf::By(0.9)), Some(Leaf::By(-0.9)), Some(Leaf::First), Some(Leaf::Last), None, None]);
    }

    #[test]
    fn what_a_model_gets() {
        let quotes = [quote("one\n\n  two", "why?\nreally"), quote("three", "")];
        assert_eq!(pack(&quotes, " Do both. "), "> one\n>\n>   two\n\nwhy?\nreally\n\n> three\n\nDo both.");
        assert_eq!((pack(&[], " x "), pack(&[quote("a", "")], "")), ("x".into(), "> a".into()));
    }

    #[test]
    fn it_can_be_written_anew() {
        let sets = [vec![quote("a", "b")], vec![quote("a", ""), quote("b\n\n> c", "d\n\ne"), quote("```\nx", "")], vec![quote(">", "1")]];
        for quotes in sets {
            for text in ["", "rest", "rest\n\nmore\n```\n> code\n```"] {
                let sent = pack(&quotes, text);
                let (back, rest) = unpack(&sent);
                assert_eq!(pack(&back, &rest), sent);
                assert_eq!(back.iter().map(|q| &q.text).collect::<Vec<_>>(), quotes.iter().map(|q| &q.text).collect::<Vec<_>>());
            }
        }
        // The last reply comes back in the box, where it can be changed at once.
        assert_eq!(unpack("> a\n\nb"), (vec![quote("a", "")], "b".into()));
    }

    #[test]
    fn a_mark_typed_by_hand_is_kept() {
        for text in ["> a\nb", "hello\n> a", "x > y", ">>> import os", ">", "```\n> a\n```", "> a\n>\n\nb"] {
            assert_eq!(unpack(text), (vec![], text.into()), "{text}");
        }
        assert_eq!(split("hello\n> a\nyes"), [Part::Own("hello".into()), Part::Quote("a".into()), Part::Own("yes".into())]);
        assert_eq!(split(">>> x\n```\n> y\n```"), [Part::Own(">>> x\n```\n> y\n```".into())]);
    }

    #[test]
    fn a_title_comes_from_the_person() {
        assert_eq!([own("> a\n\nwhy?\n\n> b\n\nand"), own("> only"), own("plain\ntext")], ["why?\n\nand", "only", "plain\ntext"]);
    }

    #[test]
    fn long_words_lose_their_middle() {
        let long = quoted(&"ä".repeat(LONGEST + 1));
        assert!(long.contains("\n[…]\n") && long.chars().count() < LONGEST + 10);
        assert_eq!(quoted("  a  \r\nb \n"), "a\nb");
    }
}
