//! The way through the chat on screen: finding words in it, the list of the person's own messages at its right edge, and
//! what Up brings back into an empty box. Nothing of it is stored or sent.

use super::quote::{self, Part};
use super::{Chat, Message};
use crate::features::{BARE, Event, Feature};
use crate::graph::ink;
use crate::look::*;
use crate::{Page, Luma};
use gpui_kit::base::SelectableText;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::text::{RangeHighlight, RenderedText, TextViewState};
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;

const NAME: &str = "Find in this chat";

pub const FEATURE: Feature = Feature {
    id: "trail",
    start: Some(Luma::trail_start),
    news: Some(Luma::trail_news),
    deeds: &[("find_in_chat", NAME, "ctrl-f", Luma::trail_open)],
    over_chat: Some(Luma::trail_bar),
    beside_chat: Some(Luma::trail_list),
    ..BARE
};

/// It looks from so many letters on, as Ctrl+K does.
const LEAST: usize = 2;
/// How much of the text under a place comes into sight with it: so many lines, or letters where the lines are long.
const LINES: usize = 5;
const LETTERS: usize = 400;
/// The strokes are there from so many messages on, on a page this wide, and there are never more than so many.
const FEW: usize = 3;
const ROOM: f32 = 880.;
const MOST: usize = 30;

/// A message, and which of its places: first those in the person's words, then those in the answer.
#[derive(Clone, Copy, PartialEq, Debug)]
struct At {
    i: usize,
    n: usize,
}

/// How many places a message has.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Count {
    mine: usize,
    said: usize,
    /// In what else stands openly there, such as why it failed. These have no marks of their own.
    beside: usize,
}

pub struct Trail {
    field: Entity<InputState>,
    open: bool,
    /// The field has the cursor.
    busy: bool,
    /// Whose places these are.
    chat: String,
    /// What is typed.
    words: String,
    /// For each message how long its texts were when it was looked through, and what was in it.
    counts: Vec<((usize, usize, usize), Count)>,
    at: Option<At>,
    /// The message at the top before the typing began to move the chat. None: it stood at its end.
    from: Option<usize>,
    /// The place still has to be scrolled to.
    wants: Cell<bool>,
    /// The message gone to last, for as long as the chat shows its end with it. Without this it would move on.
    stays: Cell<Option<usize>>,
    /// It was scrolled there, and the list has not been drawn since.
    landing: bool,
    /// Answers with marks, by their place. They stay until another chat is on screen: the ordinary view of a long answer
    /// starts empty, and the chat would lose its place.
    views: HashMap<usize, View>,
    /// The pointer is on the list, and how far that is scrolled.
    over: bool,
    scroll: ScrollHandle,
    /// What Up brought back: how far from the newest, and the words as they were put in.
    back: Option<(usize, SharedString)>,
    _heard: Vec<Subscription>,
}

struct View {
    text: SharedString,
    state: Entity<TextViewState>,
    /// It has been read, so it has its height.
    read: bool,
    /// The text as it was drawn, the words, and which place was the current one.
    marked: Option<(RenderedText, String, Option<usize>)>,
    _seen: Subscription,
}

impl Trail {
    pub fn new(window: &mut Window, cx: &mut Context<Luma>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(NAME));
        let heard = cx.subscribe_in(&field, window, |this: &mut Luma, _, event: &InputEvent, window, cx| this.trail_heard(event, window, cx));
        Self {
            field,
            open: false,
            busy: false,
            chat: String::new(),
            words: String::new(),
            counts: vec![],
            at: None,
            from: None,
            wants: Cell::new(false),
            stays: Cell::new(None),
            landing: false,
            views: HashMap::new(),
            over: false,
            scroll: ScrollHandle::new(),
            back: None,
            _heard: vec![heard],
        }
    }
}

impl Count {
    fn all(self) -> usize {
        self.mine + self.said + self.beside
    }
}

/// Where these words stand in the text. Large and small letters are alike.
fn hits(text: &str, words: &str) -> Vec<Range<usize>> {
    if words.is_empty() {
        return vec![];
    }
    // A few letters have another length when they are small, and every place after them would be a wrong one.
    let low = |c: char| Some(c.to_lowercase()).filter(|low| low.len() == 1).and_then(|mut low| low.next()).filter(|low| low.len_utf8() == c.len_utf8()).unwrap_or(c);
    let small = |t: &str| t.chars().map(low).collect::<String>();
    let (text_low, low) = (small(text), small(words));
    text_low.match_indices(&low).map(|(i, found)| i..i + found.len()).filter(|r| text.get(r.clone()).is_some()).collect()
}

/// An answer about as it is drawn: without the signs that make words bold, code or a link, unless one of those is looked for.
fn plain<'a>(answer: &'a str, words: &str) -> Cow<'a, str> {
    let sign = |c| matches!(c, '*' | '`');
    if words.contains(sign) || !answer.contains(['*', '`', '_', '\\', '&', ']', '\n']) {
        return answer.into();
    }
    let (mut out, mut code) = (String::with_capacity(answer.len()), false);
    let mut lines = answer.lines().peekable();
    while let Some(line) = lines.next() {
        let fence = line.trim_start().starts_with("```");
        code ^= fence;
        match code || fence {
            true => out.extend(line.chars().filter(|c| !sign(*c))),
            false => unmarked(line, words.contains('_'), &mut out),
        }
        // The lines of a paragraph are drawn as one.
        let block = |l: &str| l.trim().is_empty() || l.trim_start().starts_with(['#', '|', '>', '-', '+', '*', '`']) || l.trim_start().starts_with(|c: char| c.is_ascii_digit());
        let goes_on = !code && !fence && !line.trim().is_empty() && !line.starts_with(['#', '|']) && !line.ends_with("  ") && lines.peek().is_some_and(|next| !block(next));
        out.push(if goes_on { ' ' } else { '\n' });
    }
    out.into()
}

/// Puts a line there without its marks. `keep`: a line under words is looked for too.
fn unmarked(line: &str, keep: bool, out: &mut String) {
    let (mut rest, mut before, mut links) = (line, ' ', 0);
    while let Some(c) = rest.chars().next() {
        let after = rest[c.len_utf8()..].chars().next().unwrap_or(' ');
        let named = [("&lt;", '<'), ("&gt;", '>'), ("&amp;", '&'), ("&quot;", '"'), ("&#39;", '\''), ("&nbsp;", '\u{a0}')];
        let (drawn, long) = match c {
            '\\' if after.is_ascii_punctuation() => (Some(after), 2),
            '*' | '`' => (None, 1),
            '_' if !keep && !(before.is_alphanumeric() && after.is_alphanumeric()) => (None, 1),
            '&' => named.iter().find(|(name, _)| rest.starts_with(name)).map_or((Some(c), 1), |(name, sign)| (Some(*sign), name.len())),
            '[' if rest.find("](").is_some_and(|at| rest[at..].contains(')') && !rest[1..at].contains('[')) => {
                links += 1;
                (None, 1)
            }
            ']' if links > 0 && after == '(' => {
                links -= 1;
                (None, rest.find(')').map_or(1, |at| at + 1))
            }
            _ => (Some(c), c.len_utf8()),
        };
        out.extend(drawn);
        (before, rest) = (c, &rest[long..]);
    }
}

/// What has to be in sight below a place: the lines right after it. At the very edge the way to the end would lie on it.
fn below(text: &str, at: usize) -> usize {
    let Some(rest) = text.get(at..) else { return at.min(text.len()) };
    let lines = rest.match_indices('\n').nth(LINES - 1).map_or(rest.len(), |(i, _)| i);
    let letters = rest.char_indices().nth(LETTERS).map_or(rest.len(), |(i, _)| i);
    at + lines.min(letters)
}

/// How many places come before this one.
fn rank(all: &[Count], at: At) -> usize {
    all.iter().take(at.i).map(|c| c.all()).sum::<usize>() + at.n
}

fn nth(all: &[Count], k: usize) -> Option<At> {
    let mut left = k;
    all.iter().enumerate().find_map(|(i, c)| {
        let here = left < c.all();
        left = if here { left } else { left - c.all() };
        here.then_some(At { i, n: left })
    })
}

fn total(all: &[Count]) -> usize {
    all.iter().map(|c| c.all()).sum()
}

/// The place that a search starts at: the first one from the message at the top on, or the last of all if the chat
/// stands at its end.
fn begin(all: &[Count], top: Option<usize>) -> Option<At> {
    let last = total(all).checked_sub(1)?;
    nth(all, top.map_or(last, |i| rank(all, At { i, n: 0 }).min(last)))
}

/// Whether it is still there. Its message may be gone since.
fn stands(all: &[Count], at: &At) -> bool {
    all.get(at.i).is_some_and(|c| at.n < c.all())
}

/// The next place or the one before. After the last comes the first.
fn step(all: &[Count], at: At, back: bool) -> Option<At> {
    let n = total(all);
    let k = rank(all, at) + if back { n.checked_sub(1)? } else { 1 };
    nth(all, k.checked_rem(n)?)
}

/// What the person wrote in a message, without the words it answers.
fn own(prompt: &str) -> impl Iterator<Item = String> {
    quote::split(prompt).into_iter().filter_map(|p| if let Part::Own(words) = p { Some(words) } else { None })
}

/// A message in a line of the list.
fn first_line(prompt: &str) -> String {
    let words = quote::own(prompt);
    let mut lines = words.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.clone().find(|l| !l.starts_with("```")).or_else(|| lines.next());
    first.unwrap_or("A picture").into()
}

/// How many strokes stand for so many messages, and which one is for this message.
fn strokes(n: usize, now: usize) -> (usize, usize) {
    let shown = n.min(MOST);
    let lit = if n > shown { (now as f32 * (shown - 1) as f32 / (n - 1) as f32).round() as usize } else { now };
    (shown, lit.min(shown.saturating_sub(1)))
}

/// Where Up and Down lead from here, with so many messages to bring back. None: nowhere. Some(None): to the empty box.
fn again(n: usize, back: Option<usize>, older: bool) -> Option<Option<usize>> {
    // Messages may be gone since.
    match (back.filter(|k| *k < n), older) {
        (None, true) => (n > 0).then_some(Some(0)),
        (Some(k), true) => (k + 1 < n).then_some(Some(k + 1)),
        (Some(k), false) => Some(k.checked_sub(1)),
        (None, false) => None,
    }
}

/// With a space where the words would open the list of what starts with `/` or `@`. Sending takes it away again.
fn spaced(words: String) -> String {
    let command = words.starts_with('/') && !words.contains(char::is_whitespace);
    let named = words.rsplit(char::is_whitespace).next().is_some_and(|last| last.starts_with('@'));
    if command || named { words + " " } else { words }
}

/// Of what is typed, what is looked for.
fn sought(typed: &str) -> &str {
    if typed.trim().chars().count() < LEAST { "" } else { typed }
}

impl Message {
    /// The person sent it. What a chief gets as results is no message of theirs, nor is a plan that a model wrote.
    fn is_own(&self) -> bool {
        (!self.prompt.is_empty() || !self.pictures.is_empty()) && !self.has_more() && !self.foreign
    }

    /// What else can be read in it without a click.
    fn beside(&self) -> impl Iterator<Item = &str> {
        self.notes.iter().map(|n| &**n).chain(self.error.as_deref()).chain(self.asks.iter().map(|a| &*a.text))
    }

    /// What there is to go to: the words, or the person's own messages while nothing is typed.
    fn places(&self, typed: &str) -> Count {
        if typed.trim().is_empty() {
            return Count { mine: self.is_own().into(), ..Default::default() };
        }
        let words = sought(typed);
        let beside = self.beside().map(|t| hits(t, words).len()).sum();
        Count { mine: own(&self.prompt).map(|t| hits(&t, words).len()).sum(), said: hits(&plain(self.reply.trim(), words), words).len(), beside }
    }

    fn sizes(&self) -> (usize, usize, usize) {
        (self.prompt.len(), self.reply.len(), self.beside().map(str::len).sum())
    }
}

impl Chat {
    fn own_messages(&self) -> impl DoubleEndedIterator<Item = (usize, &Message)> {
        self.messages.iter().enumerate().filter(|(_, m)| m.is_own())
    }

    /// What the person said to it, the oldest first, without quotes and pictures. What waits was said too.
    fn sent(&self) -> Vec<String> {
        let waits = self.next.given.iter().chain(&self.next.soon).chain(&self.next.waiting).filter(|w| !w.foreign).map(|w| crate::recipes::shown(&w.text));
        let all = self.own_messages().map(|(_, m)| m.prompt.to_string()).chain(waits);
        let mut all: Vec<_> = all.map(|text| own(&text).collect::<Vec<_>>().join("\n\n")).filter(|text| !text.trim().is_empty()).collect();
        all.dedup();
        all
    }
}

impl Luma {
    fn trail_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (view, home) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == home && view.update(cx, |this, cx| this.trail_key(&event.keystroke, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        self.parts.trail._heard.push(keys);
    }

    /// The line is there, for the chat on screen.
    fn trail_here(&self) -> bool {
        self.parts.trail.open && self.parts.trail.chat == self.current
    }

    /// What is in the box now did not come from Up, also if the same words are typed again.
    pub(super) fn trail_sent(&mut self) {
        self.parts.trail.back = None;
    }

    /// The person is typing in it, so nothing may pull the chat away.
    pub(super) fn trail_holds(&self) -> bool {
        self.trail_here() && self.parts.trail.busy
    }

    fn trail_news(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Frame { chat, .. } if *chat == self.current => self.trail_stay(window, cx),
            Event::Sent { chat } | Event::Joined { chat } if *chat == self.current => {
                if self.trail_holds() {
                    self.trail_stay(window, cx);
                } else {
                    self.parts.trail.stays.set(None);
                }
                self.trail_anew();
            }
            Event::Ended { chat, .. } if *chat == self.current => self.trail_anew(),
            Event::Shown { chat } => {
                // Whoever leaves by a key is never told that the pointer left the list.
                self.parts.trail.over = false;
                if self.parts.trail.chat != *chat {
                    return self.trail_reset(window, cx);
                }
                self.trail_anew();
                // It was typed while the messages were still on their way.
                if self.trail_holds() && self.parts.trail.at.is_none() && !sought(&self.parts.trail.words).is_empty() {
                    self.trail_step(false, window, cx);
                }
            }
            _ => {}
        }
    }

    /// Lets go of all that was about another chat.
    fn trail_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let t = &mut self.parts.trail;
        t.chat.clone_from(&self.current);
        (t.open, t.busy, t.at, t.from, t.back) = (false, false, None, None, None);
        t.words.clear();
        t.counts.clear();
        t.views.clear();
        t.wants.set(false);
        t.stays.set(None);
        t.field.update(cx, |field, cx| field.set_value("", window, cx));
    }

    /// Looks through all messages again. Another one of the same length may stand in the place of an old one.
    fn trail_anew(&mut self) {
        self.parts.trail.counts.clear();
        self.trail_look();
    }

    /// Keeps what is in each message, so that only one that changed is looked through when the line is drawn.
    /// A place that is gone is let go of.
    fn trail_look(&mut self) {
        if self.trail_here() {
            let all = self.trail_counts();
            let sizes: Vec<_> = self.chat().into_iter().flat_map(|c| &c.messages).map(Message::sizes).collect();
            let t = &mut self.parts.trail;
            t.at = t.at.filter(|at| stands(&all, at));
            t.counts = sizes.into_iter().zip(all).collect();
        }
    }

    fn trail_counts(&self) -> Vec<Count> {
        self.chat().map_or(0..0, |c| 0..c.messages.len()).map(|i| self.trail_count(i)).collect()
    }

    fn trail_count(&self, i: usize) -> Count {
        let t = &self.parts.trail;
        let Some(m) = self.chat().and_then(|c| c.messages.get(i)) else { return Count::default() };
        t.counts.get(i).filter(|(sizes, _)| *sizes == m.sizes()).map_or_else(|| m.places(&t.words), |(_, count)| *count)
    }

    /// The message at the top of the screen, or none if the chat stands at its end.
    fn trail_top(&self, cx: &App) -> Option<usize> {
        let scroller = self.scroller.read(cx);
        Some(scroller.logical_scroll_top().item_ix).filter(|i| *i < scroller.item_count())
    }

    /// Which of the person's messages is being read.
    fn trail_reading(&self, cx: &App) -> Option<usize> {
        let (t, chat, top) = (&self.parts.trail, self.chat()?, self.trail_top(cx));
        if top.is_some() && !t.landing {
            t.stays.set(None);
        }
        let mut all = chat.own_messages().map(|(i, _)| i);
        let Some(at) = top.or(t.stays.get()) else { return all.next_back() };
        let first = all.next()?;
        Some(all.take_while(|i| *i <= at).last().unwrap_or(first))
    }

    /// Puts a message at the top.
    fn trail_to(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.scroller.update(cx, |s, cx| s.scroll_to_item(i, cx));
        let t = &mut self.parts.trail;
        t.stays.set(Some(i));
        // What a key asks for comes before the next picture is laid out, so that it stands there only after the one after it.
        if !std::mem::replace(&mut t.landing, true) {
            cx.on_next_frame(window, |_, window, cx| {
                cx.on_next_frame(window, |this, _, cx| {
                    this.parts.trail.landing = false;
                    if this.trail_top(cx).is_some() {
                        this.parts.trail.stays.set(None);
                    }
                    cx.notify();
                })
            });
        }
        cx.notify();
    }

    /// While a chat shows its end it follows what is written, and would pull the place away. Once there is more below it than
    /// fits on the screen, it stands still by itself.
    fn trail_stay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.parts.trail.stays.get().filter(|_| !self.parts.trail.landing) else { return };
        if self.trail_top(cx).is_some() {
            return self.parts.trail.stays.set(None);
        }
        self.trail_to(i, window, cx);
        let seeks = self.trail_here() && !sought(&self.parts.trail.words).is_empty();
        self.parts.trail.wants.set(seeks && self.parts.trail.at.is_some_and(|at| at.i == i));
    }

    /// Always from the top of the message, also if that is there already: the chat scrolls only as far as it has to, and so
    /// the place ends at the same height each time.
    fn trail_go(&mut self, at: At, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.trail.at = Some(at);
        self.trail_to(at.i, window, cx);
        let count = self.trail_count(at.i);
        if sought(&self.parts.trail.words).is_empty() || at.n >= count.mine + count.said {
            self.show_found(at.i, cx);
        } else {
            self.parts.trail.wants.set(true);
        }
    }

    fn trail_step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.trail_look();
        let (t, all) = (&self.parts.trail, self.trail_counts());
        let at = if t.words.trim().is_empty() { self.trail_reading(cx).map(|i| At { i, n: 0 }) } else { t.at };
        if let Some(next) = at.map_or_else(|| begin(&all, t.from), |at| step(&all, at, back)) {
            self.parts.trail.from = Some(next.i);
            self.trail_go(next, window, cx);
        }
    }

    fn trail_heard(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Focus => (self.parts.trail.busy, self.parts.trail.from) = (true, self.trail_top(cx)),
            // Whoever looks something up in another program comes back to the place.
            InputEvent::Blur => self.parts.trail.busy &= !window.is_window_active(),
            InputEvent::PressEnter { shift, .. } if self.trail_here() => self.trail_step(*shift, window, cx),
            InputEvent::Change if self.trail_here() => {
                let words = self.parts.trail.field.read(cx).value().to_string();
                if words.trim().is_empty() {
                    self.parts.trail.from = self.trail_top(cx);
                }
                let seeks = !sought(&words).is_empty();
                (self.parts.trail.words, self.parts.trail.at) = (words, None);
                self.trail_anew();
                // From where the chat stood before the first letter, or each one would lead further away.
                if let Some(at) = begin(&self.trail_counts(), self.parts.trail.from).filter(|_| seeks) {
                    self.trail_go(at, window, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn trail_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Chat && !self.beside() {
            self.go(Page::Chat, window, cx);
        }
        if !self.chat().is_some_and(|c| c.loading || !c.messages.is_empty()) {
            let shut = self.chat().is_some_and(|c| c.unread);
            return self.say(if shut { "The messages of this chat could not be read." } else { "There is nothing to find in this chat yet." }, window, cx);
        }
        if self.parts.trail.chat != self.current {
            self.trail_reset(window, cx);
        }
        let (top, t) = (self.trail_top(cx), &mut self.parts.trail);
        t.from = top;
        // The words of the last time are still there, but the chat may have moved on.
        t.at = t.at.filter(|at| top.or(t.stays.get()) == Some(at.i));
        self.parts.trail.open = true;
        self.trail_anew();
        self.trail_focus(window, cx);
        // What closes gives the cursor to the message box a moment later.
        if self.dialog_open {
            cx.on_next_frame(window, |_, window, cx| cx.on_next_frame(window, |this, window, cx| if this.trail_here() { this.trail_focus(window, cx) }));
        }
        cx.notify();
    }

    fn trail_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.trail.field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }

    fn trail_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.parts.trail.open, self.parts.trail.busy) = (false, false);
        self.parts.trail.wants.set(false);
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// True when the key was for the line, or for what Up brings back.
    fn trail_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dialog_open || self.palette.is_some() || key.modifiers.modified() {
            return false;
        }
        let up = key.key == "up";
        self.parts.trail.busy &= self.parts.trail.field.focus_handle(cx).is_focused(window);
        if self.trail_here() && self.parts.trail.busy {
            match key.key.as_str() {
                "up" | "down" => self.trail_step(up, window, cx),
                "escape" => self.trail_close(window, cx),
                _ => return false,
            }
            return true;
        }
        (up || key.key == "down") && self.input.focus_handle(cx).is_focused(window) && self.trail_again(up, window, cx)
    }

    /// Brings back what was sent before, or goes on from there as long as nothing was changed in it.
    fn trail_again(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let input = self.input.read(cx);
        let (text, rests) = (input.value(), input.selected_range().is_empty());
        let back = self.parts.trail.back.as_ref().filter(|(_, words)| *words == text && rests && input.cursor() == text.len()).map(|b| b.0);
        if back.is_none() && !text.is_empty() {
            return false;
        }
        // The lists of what starts with / and @ have the keys while they are open. Other lines there take none.
        if self.recipes_offers(cx) || crate::skills::FEATURE.over_box.is_some_and(|draw| draw(self, cx).is_some()) {
            return false;
        }
        let mut all = self.chat().map(Chat::sent).unwrap_or_default();
        let Some(next) = again(all.len(), back, older) else { return back.is_some() };
        let words = next.map(|k| spaced(all.swap_remove(all.len() - 1 - k))).unwrap_or_default();
        self.write(words, window, cx);
        self.parts.trail.back = next.map(|k| (k, self.input.read(cx).value()));
        true
    }

    fn trail_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = &self.parts.trail;
        let chat = self.chat().filter(|_| self.trail_here())?;
        let all = self.trail_counts();
        let n = total(&all);
        // Without one it is the place that the next key leads to.
        let at = t.at.filter(|at| stands(&all, at)).or_else(|| begin(&all, t.from));
        let says = match (t.words.trim().is_empty(), sought(&t.words).is_empty()) {
            _ if chat.loading => String::new(),
            (true, _) => self.trail_reading(cx).map(|i| format!("Your message {} of {n}", rank(&all, At { i, n: 0 }) + 1)).unwrap_or_default(),
            (_, true) => String::new(),
            _ => at.map_or_else(|| "Nothing found".into(), |at| format!("{} of {n}", rank(&all, at) + 1)),
        };
        let go = |id: &'static str, icon, name: &'static str, tip: &'static str| Button::new(id).ghost().small().icon(icon).tooltip(tip).accessibility_label(name);
        let to = |back: bool| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.trail_step(back, window, cx);
                this.parts.trail.field.update(cx, |field, cx| field.focus(window, cx));
            })
        };
        let buttons = row()
            .flex_none()
            .gap(px(2.))
            .child(go("trail-up", IconName::ChevronUp, "Previous", "Previous (Shift+Enter)").disabled(n == 0).on_click(to(true)))
            .child(go("trail-down", IconName::ChevronDown, "Next", "Next (Enter)").disabled(n == 0).on_click(to(false)))
            .child(go("trail-close", IconName::Close, "Close", "Close (Esc)").on_click(cx.listener(|this, _, window, cx| this.trail_close(window, cx))));
        let field = div().flex_1().min_w(px(120.)).max_w(px(320.)).child(Input::new(&t.field).small().bg(rgb(INSET)).aria_label(NAME));
        // It keeps its width, so that the buttons stay under the pointer while the number grows.
        let wide = if t.words.trim().is_empty() { 142. } else { 86. };
        let says = small().id("trail-says").test_support().role(Role::Status).aria_label(says.clone()).flex_none().w(px(wide)).truncate().text_color(rgb(SOFT)).child(says);
        Some(row().flex_none().w_full().h(px(44.)).px(px(22.)).gap_3().border_b_1().border_color(rgb(LINE)).child(field).child(says).child(buttons).into_any_element())
    }

    /// The answer with its marks, once its text was read. None: draw it as always. This runs while the list of messages is
    /// laid out, so nothing here may ask that list anything.
    pub(super) fn trail_view(&mut self, i: usize, words: &SharedString, cx: &mut Context<Self>) -> Option<Entity<TextViewState>> {
        if self.parts.trail.chat != self.current || words.is_empty() {
            return None;
        }
        let seeks = if self.trail_here() { sought(&self.parts.trail.words).to_string() } else { String::new() };
        let count = if seeks.is_empty() { Count::default() } else { self.trail_count(i) };
        let t = &mut self.parts.trail;
        if !t.views.contains_key(&i) {
            if count.said == 0 {
                return None;
            }
            let state = cx.new(|cx| TextViewState::markdown(words, cx));
            let seen = cx.observe(&state, |_, _, cx| cx.notify());
            t.views.insert(i, View { text: words.clone(), state, read: false, marked: None, _seen: seen });
        }
        let view = t.views.get_mut(&i)?;
        let state = view.state.clone();
        if view.text != *words {
            state.update(cx, |s, cx| s.set_text(words, cx));
            view.text = words.clone();
        }
        if !view.read {
            if state.read(cx).is_parsing() {
                return None;
            }
            view.read = true;
        }
        let now = t.at.filter(|at| at.i == i && !seeks.is_empty()).and_then(|at| at.n.checked_sub(count.mine)).filter(|n| *n < count.said);
        let shows = (state.read(cx).rendered_text(), seeks, now);
        let goes = now.is_some() && t.wants.get();
        let new = view.marked.as_ref() != Some(&shows);
        if !new && !goes {
            return Some(state);
        }
        // What is drawn can have one place less than its source, such as in a link. Then the nearest one is taken.
        let found = hits(shows.0.as_str(), &shows.1);
        let now = now.map(|n| n.min(found.len().saturating_sub(1)));
        if new {
            let mark = |(n, range): (usize, &Range<usize>)| {
                if Some(n) == now { RangeHighlight::new(range.clone(), rgb(LIGHT)).with_foreground(rgb(DARK)) } else { RangeHighlight::new(range.clone(), ink(LIGHT, 0.18)) }
            };
            state.update(cx, |s, cx| {
                if found.is_empty() || s.set_range_highlights(found.iter().enumerate().map(mark), cx).is_err() {
                    s.clear_range_highlights(cx);
                }
            });
        }
        if goes {
            t.wants.set(false);
            match now.and_then(|n| found.get(n)) {
                Some(range) => {
                    let end = below(shows.0.as_str(), range.start);
                    let _ = state.update(cx, |s, cx| s.reveal_range(end..end, cx));
                }
                None => self.show_found(i, cx),
            }
        }
        self.parts.trail.views.get_mut(&i)?.marked = Some(shows);
        Some(state)
    }

    /// Some of the person's words in a message, with their marks. `before` counts the places in the parts above.
    pub(super) fn trail_words(&self, i: usize, before: &mut usize, id: SharedString, words: String) -> SelectableText {
        let t = &self.parts.trail;
        let found = if self.trail_here() { hits(&words, sought(&t.words)) } else { vec![] };
        let now = t.at.filter(|at| at.i == i).and_then(|at| at.n.checked_sub(*before)).filter(|n| *n < found.len());
        *before += found.len();
        let end = now.map(|n| below(&words, found[n].start));
        let mark = |(n, range): (usize, Range<usize>)| {
            let (ground, color) = if Some(n) == now { (rgb(LIGHT).into(), Some(rgb(DARK).into())) } else { (ink(LIGHT, 0.18), None) };
            (range, HighlightStyle { background_color: Some(ground), color, ..Default::default() })
        };
        let text = SelectableText::new(id, words).in_paint_order();
        let text = if found.is_empty() { text } else { text.highlights(found.into_iter().enumerate().map(mark)) };
        // Only in one picture, or it would pull the reader back whenever the message comes into sight.
        match end.filter(|_| t.wants.take()) {
            Some(end) => text.reveal_range(end..end),
            None => text,
        }
    }

    /// The button that lists what the person asked, from which each leads back to its answer.
    pub fn trail_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat().filter(|c| !c.loading && c.known.origin != crate::chief::FEATURE.id)?;
        let all: Vec<_> = chat.own_messages().map(|(i, m)| (i, SharedString::from(first_line(&m.prompt)))).collect();
        let (n, reading, view, high) = (all.len(), self.trail_reading(cx), cx.entity(), Room::now().high * 0.6);
        if n == 0 {
            return None;
        }
        let list = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            all.iter().enumerate().fold(menu.max_h(px(high)).scrollable(true), |menu, (k, (i, words))| {
                let (i, words, view) = (*i, words.clone(), view.clone());
                let name = words.clone();
                let line = PopupMenuItem::element(move |_, _| row().w(px(320.)).gap_2().child(small().flex_none().w(px(22.)).text_size(px(11.)).child(format!("{}", k + 1))).child(div().flex_1().min_w_0().truncate().child(words.clone())));
                menu.item(line.accessibility_label(name).checked(Some(i) == reading).on_click(move |_, window, cx| view.update(cx, |this, cx| {
                    this.trail_to(i, window, cx);
                    this.show_found(i, cx);
                })))
            })
        };
        let icon = Icon::empty().path("icons/list.svg");
        Some(Button::new("prompts").ghost().small().icon(icon).label(format!("Prompts {n}")).tooltip("What you asked in this chat. Click one to go back to it.").accessibility_label("What you asked").dropdown_menu(list).into_any_element())
    }

    /// The strokes at the right edge, one for each message of the person's, and the list that they open into.
    fn trail_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let room = Room::now();
        let chat = self.chat().filter(|c| self.page == Page::Chat && room.page >= ROOM && !c.loading && c.known.origin != crate::chief::FEATURE.id)?;
        let all: Vec<_> = chat.own_messages().collect();
        if all.len() < FEW {
            return None;
        }
        let t = &self.parts.trail;
        let reading = self.trail_reading(cx);
        let now = all.iter().position(|(i, _)| Some(*i) == reading).unwrap_or_default();
        let list = div().id("trail-list").test_support().aria_label("What you asked").on_hover(cx.listener(move |this, over: &bool, _, cx| this.trail_point(*over, now, cx)));
        let list = if t.over {
            let line = |(i, m): &(usize, &Message)| {
                let (i, words) = (*i, first_line(&m.prompt));
                entry(("trail-line", i), Some(i) == reading).aria_label(words.clone()).child(div().truncate().text_size(px(12.5)).child(words)).on_click(cx.listener(move |this, _, window, cx| {
                    this.trail_to(i, window, cx);
                    this.show_found(i, cx);
                }))
            };
            let lines = col().id("trail-lines").track_scroll(&t.scroll).overflow_y_scroll().max_h(px(room.high * 0.6)).p(px(6.)).gap(px(1.)).children(all.iter().map(line));
            list.occlude().on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.parts.trail.over = false;
                cx.notify();
            })).child(panel().w(px(300.)).shadow_lg().child(lines))
        } else {
            let (shown, lit) = strokes(all.len(), now);
            let stroke = |k: usize| div().h(px(2.)).rounded_full().map(|d| if k == lit { d.w(px(16.)).bg(rgb(LIGHT)) } else { d.w(px(12.)).bg(rgb(EDGE)) });
            list.on_click(cx.listener(move |this, _, _, cx| this.trail_point(true, now, cx))).child(col().w(px(36.)).py_2().items_end().gap(px(6.)).children((0..shown).map(stroke)))
        };
        // The room above and below takes no clicks from the messages.
        Some(div().absolute().right(px(18.)).top(px(56.)).bottom(px(140.)).flex().items_center().child(list).into_any_element())
    }

    /// The pointer came to the strokes, or left the list.
    fn trail_point(&mut self, over: bool, now: usize, cx: &mut Context<Self>) {
        let t = &mut self.parts.trail;
        if over && !t.over {
            t.scroll.scroll_to_item(now);
        }
        t.over = over;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{At, Chat, Count, Message, again, begin, below, first_line, hits, nth, plain, rank, sought, spaced, stands, step, strokes, total};
    use crate::chat::pictures::Words;

    fn counts(all: &[(usize, usize)]) -> Vec<Count> {
        all.iter().map(|(mine, said)| Count { mine: *mine, said: *said, beside: 0 }).collect()
    }

    #[test]
    fn large_and_small_letters_are_alike() {
        assert_eq!(hits("at sub_1400a0, sub_1400", "SUB_1400"), [3..11, 15..23]);
        assert_eq!(hits("aaaa", "aa"), [0..2, 2..4]);
        assert!(hits("anything", "").is_empty() && hits("", "a").is_empty());
        // The small İ is longer than the large one.
        for (text, words) in [("İx and X", "x"), ("straße STRASSE", "ß"), ("İİ", "i̇"), ("Ünder über", "ü")] {
            assert!(hits(text, words).into_iter().all(|r| text.get(r).is_some()), "{text}");
        }
        assert_eq!((hits("İx and X", "x"), hits("Ünder über", "ü")), (vec![2..3, 8..9], vec![0..2, 7..9]));
        // One such letter changes nothing for the others.
        assert_eq!((hits("İ and Änderung", "änderung"), hits("İ sub ẞ", "SUB")), (vec![7..16], vec![3..6]));
    }

    #[test]
    fn what_shows_is_found() {
        let found = |answer: &str, words: &str| hits(&plain(answer, words), words).len();
        assert_eq!((found("**bold** words", "bold words"), found("see `sub_1400`.", "see sub_1400."), found("**sub_**1400", "sub_1400")), (1, 1, 1));
        assert_eq!(plain("int *p in `x`", "*p"), "int *p in `x`");
        assert_eq!((found("snake_case _so_ it is", "case so it"), found("snake_case", "snake_case"), found("sub\\_1400", "sub_1400")), (1, 1, 1));
        assert_eq!((found("It calls the\nloader twice.", "the loader"), found("Run [setup.exe](https://x.y/z) twice.", "setup.exe twice"), found("if a &lt; b then", "a < b")), (1, 1, 1));
        // Lines of code and of a list stay apart, and what only looks like a link stays as it is.
        assert_eq!(plain("```\na\nb &lt;\n```\n- one\n- two\na[0] (b) [", "x"), "\na\nb &lt;\n\n- one\n- two a[0] (b) [\n");
        assert_eq!(plain("\u{e4} [\u{f6}](u) & ] \\", "x"), "\u{e4} \u{f6} & ] \\\n");
    }

    #[test]
    fn some_lines_below_a_place_come_along() {
        let short = "one\ntwo\nthree\nfour\nfive\nsix\nseven";
        assert_eq!(&short[..below(short, 1)], "one\ntwo\nthree\nfour\nfive");
        assert_eq!((below(short, 25), below(short, short.len()), below(short, 999)), (short.len(), short.len(), short.len()));
        let (long, wide) = ("a".repeat(1000), "ß".repeat(1000));
        assert_eq!((below(&long, 10), below(&wide, 10)), (410, 810));
        assert!(wide.is_char_boundary(below(&wide, 10)) && below(&wide, 3) == 3);
    }

    #[test]
    fn one_goes_from_place_to_place() {
        let mut all = counts(&[(0, 0), (1, 2), (0, 0), (0, 1), (0, 0)]);
        for k in 0..4 {
            assert_eq!(nth(&all, k).map(|at| rank(&all, at)), Some(k));
        }
        assert_eq!((total(&all), nth(&all, 4), nth(&all, 3)), (4, None, Some(At { i: 3, n: 0 })));
        let last = At { i: 3, n: 0 };
        assert_eq!((step(&all, last, false), step(&all, At { i: 1, n: 0 }, true)), (Some(At { i: 1, n: 0 }), Some(last)));
        assert_eq!((step(&all, At { i: 1, n: 0 }, false), step(&all, last, true)), (Some(At { i: 1, n: 1 }), Some(At { i: 1, n: 2 })));
        // An answer that is still written gets more of them.
        all[4].said = 3;
        assert_eq!((rank(&all, last), step(&all, last, false)), (3, Some(At { i: 4, n: 0 })));
        // The place may be gone since.
        assert!(step(&all, At { i: 9, n: 7 }, true).is_some());
        let none = counts(&[(0, 0), (0, 0)]);
        assert_eq!((stands(&all, &last), stands(&all, &At { n: last.n + 1, ..last }), stands(&all, &At { i: 9, n: 0 }), stands(&none, &last)), (true, false, false, false));
        assert_eq!((nth(&none, 0), step(&none, last, false), step(&none, last, true), step(&[], last, false)), (None, None, None, None));
    }

    #[test]
    fn a_search_starts_near_what_is_read() {
        let all = counts(&[(1, 0), (0, 0), (0, 2), (0, 0)]);
        assert_eq!((begin(&all, None), begin(&all, Some(0)), begin(&all, Some(1))), (Some(At { i: 2, n: 1 }), Some(At { i: 0, n: 0 }), Some(At { i: 2, n: 0 })));
        // Behind the last one there is only the way back.
        assert_eq!((begin(&all, Some(3)), begin(&all, Some(9))), (Some(At { i: 2, n: 1 }), Some(At { i: 2, n: 1 })));
        assert_eq!((begin(&counts(&[(0, 0)]), None), begin(&[], Some(3))), (None, None));
    }

    #[test]
    fn a_message_is_a_line() {
        assert_eq!(first_line("> what it said\n\n\nWhy that?\nAnd this?"), "Why that?");
        assert_eq!(first_line("> only quoted\n> words"), "only quoted");
        assert_eq!(first_line("```rust\nfn main() {}\n```\nDoes it run?"), "fn main() {}");
        assert_eq!((first_line("```"), first_line("")), ("```".into(), "A picture".into()));
    }

    #[test]
    fn many_messages_share_the_strokes() {
        assert_eq!((strokes(3, 1), strokes(30, 29), strokes(31, 0), strokes(31, 30)), ((3, 1), (30, 29), (30, 0), (30, 29)));
        assert_eq!((strokes(500, 0).1, strokes(500, 250).1, strokes(500, 499).1), (0, 15, 29));
        assert!((0..600).all(|now| strokes(500, now).1 < 30) && strokes(0, 0) == (0, 0));
    }

    #[test]
    fn up_goes_back_and_down_comes_forward() {
        assert_eq!((again(2, None, true), again(2, Some(0), true), again(2, Some(1), true)), (Some(Some(0)), Some(Some(1)), None));
        assert_eq!((again(2, Some(1), false), again(2, Some(0), false), again(2, None, false)), (Some(Some(0)), Some(None), None));
        assert_eq!(again(0, None, true), None);
        // The chat got shorter since.
        assert_eq!((again(0, Some(2), false), again(1, Some(1), false), again(1, Some(4), true)), (None, None, Some(Some(0))));
    }

    #[test]
    fn what_comes_back_opens_no_list() {
        for words in ["/plan", "look at @src", "@src"] {
            assert_eq!(spaced(words.into()), format!("{words} "));
        }
        for words in ["/plan the work", "mail me", "a@b", "/plan\nit", ""] {
            assert_eq!(spaced(words.into()), words);
        }
    }

    #[test]
    fn each_thing_that_was_said_comes_back_once() {
        let said = |text: &str| Message { prompt: text.to_string().into(), ..Default::default() };
        let words = |text: &str, foreign: bool| Words { text: text.into(), foreign, ..Default::default() };
        let mut chat = Chat { messages: vec![said("one"), said("one"), said("> quoted\n\ntwo\n\n> more\n\nthree"), said("> only quoted"), said("")], ..Default::default() };
        chat.messages.push(Message { whole: Some("all".into()), ..said("Results: it (done)") });
        chat.messages.push(Message { foreign: true, ..said("Do it. This is the plan: ask ^maker/model") });
        chat.next.waiting = vec![words("four", false), words("from Luma", true)];
        assert_eq!(chat.sent(), ["one", "two\n\nthree", "four"]);
        assert_eq!(chat.own_messages().map(|(i, _)| i).collect::<Vec<_>>(), [0, 1, 2, 3]);
    }

    #[test]
    fn what_is_typed_says_what_is_counted() {
        let m = Message { prompt: "> sub_1400\n\nWhere is sub_1400?".into(), reply: "**sub_1400** calls `sub_14000`.".into(), ..Default::default() };
        assert_eq!((m.places("SUB_1400"), m.places(""), m.places("  "), m.places("s")), (Count { mine: 1, said: 2, beside: 0 }, Count { mine: 1, ..Default::default() }, Count { mine: 1, ..Default::default() }, Count::default()));
        let failed = Message { error: Some("429 at sub_1400".into()), notes: vec!["sub_1400 is new".into()], ..Default::default() };
        assert_eq!((failed.places("sub_1400"), failed.places("")), (Count { beside: 2, ..Default::default() }, Count::default()));
        assert_eq!((sought("s"), sought("su"), sought(" ß "), sought("a b")), ("", "su", "", "a b"));
        assert_eq!(Message { reply: "x".into(), ..Default::default() }.places(""), Count::default());
    }
}
