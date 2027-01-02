//! What is seen of old chats: under "Import and share" in the settings, and the dialogs to pick, find and read them.

use super::{Line, Old, Open, PAGE, Reading, Turn, Work, day, many, program, size, span};
use crate::settings::entry_more;
use crate::Luma;
use crate::chat::mild;
use crate::dialog::{body, foot};
use crate::graph::ink;
use crate::look::*;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::ops::Range;

/// How high a line is among what is outside, and among the chats that are here.
const LOW: f32 = 30.;
const HIGH: f32 = 48.;
/// More of one answer than this is not laid out.
const MOST: usize = 40_000;

fn waiting(text: &'static str) -> Div {
    row().justify_center().gap_2().py(px(40.)).text_color(rgb(DIM)).child(Spinner::new().small().color(rgb(DIM).into())).child(text)
}

/// The height of a list in a dialog, for all its lines or as many as there is room for. It stays while one types.
fn high(line: f32, lines: usize) -> Pixels {
    let room = ((Room::now().high - 270.).clamp(120., 540.) / line) as usize;
    px(line * lines.max(4).min(room) as f32)
}

/// A text as it is shown.
pub(super) fn shown(text: &str) -> String {
    match text.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}\n\n*The rest is too long to be shown here.*", &text[..end]),
        None => text.trim().into(),
    }
}

/// The steps of an answer in one line.
pub(super) fn steps(tools: &str) -> Option<String> {
    let all: Vec<_> = tools.lines().filter(|l| !l.is_empty()).collect();
    (!all.is_empty()).then(|| format!("{}: {}", many(all.len(), "step"), all.iter().take(12).copied().collect::<Vec<_>>().join(", ")))
}

pub(super) fn about(old: &Old) -> String {
    let place = if old.folder.is_empty() { String::new() } else { format!("{} · ", folder(&old.folder)) };
    format!("{place}{} · {} · {}", program(&old.source), day(old.last), many(old.turns, "message"))
}

impl Luma {
    /// The rows under "Import and share".
    pub fn old_part(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let b = &self.parts.bringin;
        let first = match &b.work {
            Some(work) => self.work_row(work, cx),
            None => {
                let look = button("old-look", "Look for chats…").outline().on_click(cx.listener(|this, _, window, cx| this.look_outside(window, cx)));
                entry_more("Old chats from other programs", "From Claude Code, Codex and DeepSeek Harness.", "Copies what was said there, so you can search it here and go on with it. Nothing is read before you press the button.", look).border_t_0()
            }
        };
        if b.here.chats == 0 {
            return vec![first];
        }
        let open = button("old-list", "Open…").outline().on_click(cx.listener(|this, _, window, cx| this.list_old(window, cx)));
        let clear = button("old-clear", "Delete all…").ghost().on_click(cx.listener(|this, _, _, cx| this.drop_old(None, cx)));
        let switch = |rule: &'static str, on: bool, label: &'static str, cx: &mut Context<Self>| Switch::new(SharedString::from(format!("old-{rule}"))).checked(on).accessibility_label(label).on_click(cx.listener(move |this, on: &bool, window, cx| this.set_old(rule, *on, window, cx)));
        let (models, refusals) = ("Models may use them", "Look for refusals in them too");
        vec![
            first,
            setting(format!("{} here", many(b.here.chats, "old chat")), format!("{} from {}. Ctrl+K finds what was said in them.", many(b.here.turns as usize, "message"), many(b.here.folders, "folder")), row().gap_1().child(clear).child(open)),
            setting(models, "Models get what fits your message from old chats of the same folder, and can search them.", switch("models", b.here.models, models, cx)),
            setting(refusals, "What models turned down in them then counts on the Refusals page.", switch("refusals", b.here.refusals, refusals, cx)),
        ]
    }

    /// How far it is.
    fn work_row(&self, work: &Work, cx: &mut Context<Self>) -> Div {
        let done = work.all - work.queue.len();
        let (title, about, buttons) = match work.halted {
            Some(why) => {
                let on = button("old-on", "Go on").primary().on_click(cx.listener(|this, _, window, cx| this.go_on_bringing(window, cx)));
                let leave = button("old-leave", "Leave the rest").ghost().on_click(cx.listener(|this, _, _, cx| {
                    this.parts.bringin.work = None;
                    cx.notify();
                }));
                (format!("Stopped after {done} of {}", many(work.all, "chat")), why.to_string(), row().gap_1().child(leave).child(on))
            }
            None => {
                let stop = button("old-stop", if work.stopping { "Stopping…" } else { "Stop" }).outline().disabled(work.stopping).on_click(cx.listener(|this, _, window, cx| this.stop_bringing(window, cx)));
                (format!("Bringing in {} of {}", (done + 1).min(work.all), many(work.all, "chat")), work.queue.front().map(|c| c.title.clone()).unwrap_or_default(), row().child(stop))
            }
        };
        let words = col().gap(px(3.)).child(div().font_weight(FontWeight::MEDIUM).child(title)).child(small().truncate().child(about)).child(div().pt_1().max_w(px(420.)).child(meter(done as f32 / work.all.max(1) as f32, LIGHT)));
        labeled(words, buttons).py_2()
    }

    pub(super) fn old_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match self.parts.bringin.open.as_ref()? {
            Open::Look => self.look_form(cx),
            Open::List => self.list_form(cx),
            Open::Read(reading) => self.read_form(reading, cx),
        })
    }

    fn look_form(&self, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.parts.bringin;
        let title = "Bring in chats from other programs";
        if let Some(work) = &b.work {
            let content = body("old-work").child(self.work_row(work, cx)).child(small().child("You can close this and go on working. Settings, Import and share, shows how far it is."));
            return self.modal(620., title, "", content, foot().justify_end().child(self.cancel("Close", cx)), cx);
        }
        let inside = col().flex_1().min_h_0().px(px(18.)).py_3().gap_2();
        let content = match &b.outside {
            None => inside.child(waiting("Looking for chats")),
            Some(Err(why)) => inside.child(div().py_4().text_color(rgb(BAD)).child(why.clone())),
            Some(Ok(all)) if all.is_empty() => inside.child(empty("No chats were found. Claude Code, Codex and DeepSeek Harness keep them in the folders .claude, .codex and .dsh of your account. One that DeepSeek Harness exported has to be unpacked in Downloads.")),
            Some(Ok(_)) => inside.child(self.look_tools(cx)).child(self.look_all(cx)).child(self.look_lines(cx)),
        };
        let bytes = b.picked.iter().filter_map(|i| b.all().get(*i)).map(|c| c.size).sum();
        let n = b.picked.len();
        let note = match n {
            0 if b.all().is_empty() => String::new(),
            0 if b.all().iter().all(|c| c.here == "all") => "All of them are here already.".to_string(),
            0 => "Pictures, hidden thinking and what came out of tools stay behind. Known forms of keys are removed.".into(),
            _ => format!("{} to read. Their files stay as they are.", size(bytes)),
        };
        let go = button("old-bring", if n == 0 { "Bring in".into() } else { format!("Bring in {}", many(n, "chat")) }).primary().disabled(n == 0).on_click(cx.listener(|this, _, window, cx| this.bring_in(window, cx)));
        let foot = foot().flex_wrap().justify_end().child(small().flex_1().min_w(px(200.)).child(note)).child(self.cancel("Cancel", cx)).child(go);
        self.modal(760., title, "Tick what you want to have here.", content, foot, cx)
    }

    /// The field to search with, and whose chats are shown.
    fn look_tools(&self, cx: &mut Context<Self>) -> Div {
        let b = &self.parts.bringin;
        let of = [("", "All"), ("claude-code", "Claude Code"), ("codex", "Codex"), ("deepseek-harness", "DeepSeek")].map(|(source, name)| {
            part(SharedString::from(format!("of-{source}")), name, b.source == source).on_click(cx.listener(move |this, _, _, cx| {
                this.parts.bringin.source = source;
                this.sift(cx);
            }))
        });
        row().flex_none().flex_wrap().gap_2().child(div().flex_1().min_w(px(180.)).child(Input::new(&b.find).bg(rgb(INSET)))).child(segment().children(of))
    }

    /// One tick for all that is shown.
    fn look_all(&self, cx: &mut Context<Self>) -> Div {
        let b = &self.parts.bringin;
        let folders: Vec<_> = b.lines.iter().filter_map(|l| if let Line::Folder(chats) = l { Some(chats) } else { None }).collect();
        let chats: Vec<_> = folders.iter().flat_map(|f| f.iter().copied()).collect();
        let sum = format!("{} in {}, {}", many(chats.len(), "chat"), many(folders.len(), "folder"), size(chats.iter().filter_map(|i| b.all().get(*i)).map(|c| c.size).sum()));
        row().flex_none().gap_2().px_2().pb_1().border_b_1().border_color(rgb(LINE)).child(self.old_tick("all".into(), "All of them".into(), chats, cx)).child(div().flex_1().child("All")).child(small().child(sum))
    }

    /// A box that ticks these. It is full if all of them are ticked, or here already.
    fn old_tick(&self, id: SharedString, name: SharedString, which: Vec<usize>, cx: &mut Context<Self>) -> Checkbox {
        let b = &self.parts.bringin;
        let open: Vec<_> = which.into_iter().filter(|i| b.all().get(*i).is_some_and(|c| c.here != "all")).collect();
        let on = open.iter().filter(|i| b.picked.contains(i)).count();
        let (all, none) = (on == open.len(), open.is_empty());
        Checkbox::new(SharedString::from(format!("tick-{id}"))).checked(all).when(on > 0 && !all, |c| c.indeterminate(true)).disabled(none).accessibility_label(name).on_click(cx.listener(move |this, _, _, cx| {
            this.parts.bringin.tick(&open, !all);
            cx.notify();
        }))
    }

    fn look_lines(&self, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.parts.bringin;
        if b.lines.is_empty() {
            return div().h(high(LOW, b.most)).min_h_0().py_4().text_center().child(small().child("None match.")).into_any_element();
        }
        let draw = cx.processor(|this, range: Range<usize>, _, cx| {
            let lines = &this.parts.bringin.lines;
            range.filter_map(|at| lines.get(at)).map(|line| match line {
                Line::Folder(chats) => this.folder_line(chats, cx),
                Line::Chat(i) => this.chat_line(*i, cx),
            }).collect::<Vec<_>>()
        });
        uniform_list("old-outside", b.lines.len(), draw).h(high(LOW, b.most)).min_h_0().into_any_element()
    }

    fn folder_line(&self, chats: &[usize], cx: &mut Context<Self>) -> AnyElement {
        let b = &self.parts.bringin;
        let all: Vec<_> = chats.iter().filter_map(|i| b.all().get(*i)).collect();
        let Some(one) = all.first() else { return div().into_any_element() };
        let key = one.folder.to_lowercase();
        let open = b.unfolded.contains(&key) || !b.find.read(cx).value().trim().is_empty();
        let name: SharedString = if one.folder.is_empty() { "No folder".into() } else { folder(&one.folder).into() };
        let place = if one.gone { "The folder is not there".into() } else { mild(&one.folder) };
        let (first, last) = all.iter().fold((f64::MAX, 0f64), |(first, last), c| (first.min(c.first), last.max(c.last)));
        let tight = Room::now().tight();
        let icon = if open { IconName::ChevronDown } else { IconName::ChevronRight };
        let words = keyed(row().id(SharedString::from(format!("old-folder-{key}"))).test_support().aria_label(format!("Chats in {name}")))
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_2()
            .px_1()
            .rounded(px(5.))
            .cursor_pointer()
            .child(Icon::new(icon).xsmall().text_color(rgb(DIM)))
            .child(div().flex_none().max_w(relative(0.5)).truncate().font_weight(FontWeight::MEDIUM).child(name.clone()))
            .child(small().flex_1().min_w_0().truncate().child(if tight && !one.gone { String::new() } else { place }))
            .child(small().flex_none().child(many(all.len(), "chat")))
            .when(!tight, |d| d.child(small().flex_none().w(px(150.)).text_right().child(span(first, last))))
            .child(small().flex_none().w(px(52.)).text_right().child(size(all.iter().map(|c| c.size).sum())))
            .on_click(cx.listener(move |this, _, _, cx| {
                let unfolded = &mut this.parts.bringin.unfolded;
                if !unfolded.remove(&key) {
                    unfolded.insert(key.clone());
                }
                this.sift(cx);
            }));
        row().w_full().h(px(LOW)).px_2().gap_1().rounded(px(6.)).hover(|d| d.bg(rgb(HOVER))).child(self.old_tick(format!("folder-{}", one.folder).into(), name, chats.to_vec(), cx)).child(words).into_any_element()
    }

    fn chat_line(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.parts.bringin;
        let Some(c) = b.all().get(i) else { return div().into_any_element() };
        let name: SharedString = if c.title.is_empty() { "No title".into() } else { c.title.clone().into() };
        let (here, on) = (c.here == "all", b.picked.contains(&i));
        let state = match c.here.as_str() {
            "all" => "here",
            "part" => "partly here",
            _ => "",
        };
        let words = row()
            .id(("old-outside", i))
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_2()
            .px_1()
            .child(div().flex_1().min_w_0().truncate().text_color(rgb(if here { DIM } else { SOFT })).child(name.clone()))
            .child(small().flex_none().child(state))
            .child(small().flex_none().w(px(78.)).text_right().child(day(c.last)))
            .child(small().flex_none().w(px(52.)).text_right().child(size(c.size)))
            .when(!here, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                this.parts.bringin.tick(&[i], !on);
                cx.notify();
            })));
        row().w_full().h(px(LOW)).pl(px(34.)).pr_2().gap_1().rounded(px(6.)).hover(|d| d.bg(rgb(HOVER))).child(self.old_tick(format!("chat-{i}").into(), name, vec![i], cx)).child(words).into_any_element()
    }

    fn list_form(&self, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.parts.bringin;
        let nothing = b.here.chats == 0;
        let list = match &b.list {
            None => waiting("Looking").into_any_element(),
            Some(_) if nothing => empty("No old chats are here yet. Bring some in to search them and to go on with them.").into_any_element(),
            Some(all) if all.is_empty() => div().h(high(HIGH, b.here.chats)).min_h_0().py_4().text_center().child(small().child("None match.")).into_any_element(),
            Some(all) => {
                let draw = cx.processor(|this, range: Range<usize>, _, cx| {
                    let all = this.parts.bringin.list.as_deref().unwrap_or_default();
                    range.filter_map(|i| Some((i, all.get(i)?))).map(|(i, old)| {
                        let chat = old.chat.clone();
                        keyed(row().id(("old-chat", i)).test_support().aria_label(old.title.clone()))
                            .w_full()
                            .h(px(HIGH))
                            .px(px(10.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(HOVER)))
                            .child(pair(old.title.clone(), about(old)).flex_1())
                            .on_click(cx.listener(move |this, _, window, cx| this.read_old(&chat, None, true, window, cx)))
                    }).collect::<Vec<_>>()
                });
                uniform_list("old-chats", all.len(), draw).h(high(HIGH, b.here.chats)).min_h_0().into_any_element()
            }
        };
        let content = col().flex_1().min_h_0().px(px(18.)).py_3().gap_2().children((!nothing).then(|| div().flex_none().child(Input::new(&b.seek).bg(rgb(INSET))))).child(list);
        let more = button("old-more", if nothing { "Look for chats…" } else { "Bring in more…" }).map(|b| if nothing { b.primary() } else { b.outline() }).on_click(cx.listener(|this, _, window, cx| this.look_outside(window, cx)));
        self.modal(680., "Old chats", "Brought in from other programs.", content, foot().justify_end().child(self.cancel("Close", cx)).child(more), cx)
    }

    fn read_form(&self, reading: &Reading, cx: &mut Context<Self>) -> AnyElement {
        let old = &reading.chat;
        let end = reading.from + reading.messages.len();
        let turn = |id: &'static str, label: String, from: usize, back: bool, cx: &mut Context<Self>| {
            let chat = old.chat.clone();
            row().flex_none().justify_center().child(button(id, label).ghost().on_click(cx.listener(move |this, _, window, cx| this.read_old(&chat, Some(from), back, window, cx))))
        };
        let earlier = (reading.from > 0).then(|| turn("old-earlier", format!("Show earlier messages ({})", reading.from), reading.from.saturating_sub(PAGE), true, cx));
        let later = (end < old.turns).then(|| turn("old-later", format!("Show later messages ({})", old.turns - end), end, false, cx));
        let texts = col()
            .id(SharedString::from(format!("old-text-{}-{}", old.chat, reading.from)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.parts.bringin.scroll)
            .px(px(18.))
            .py_3()
            .gap_5()
            .children(earlier)
            .children(reading.messages.iter().map(|m| self.old_message(m, cx)))
            .children(later);
        let (gone, busy, all) = (old.gone, self.parts.bringin.work.is_some(), old.clone());
        let on = button("old-go-on", "Go on here").primary().on_click(cx.listener(move |this, _, window, cx| this.go_on_here(&all, window, cx)));
        let chat = old.chat.clone();
        let place = button("old-place", "Choose its folder…").primary().on_click(cx.listener(move |this, _, window, cx| this.place_old(&chat, window, cx)));
        let on = if gone { place } else { on };
        let all = old.clone();
        let drop = button("old-drop", "Delete…").ghost().disabled(busy).on_click(cx.listener(move |this, _, _, cx| this.drop_old(Some(all.clone()), cx)));
        let list = button("old-back", "All old chats").outline().on_click(cx.listener(|this, _, window, cx| this.back_to_old(window, cx)));
        // In a narrow window the buttons need the line, and only what cannot be done is worth another one.
        let narrow = Room::now().icons();
        let why = if gone { "Its folder is not on this PC. Choose the one to go on in. Old chats from the same folder go along." } else { "A new chat in the same folder. The model gets the end of this one." };
        let why = (gone || !narrow).then(|| small().map(|d| if narrow { d.w_full() } else { d.flex_1().min_w(px(180.)) }).child(why));
        let foot = foot().flex_wrap().justify_end().children(why).child(drop).child(list).child(self.cancel("Close", cx)).child(on);
        self.modal(820., old.title.clone(), about(old), texts, foot, cx)
    }

    /// A message and its answer, as in a chat.
    fn old_message(&self, m: &Turn, cx: &mut Context<Self>) -> Div {
        let color = maker(&m.model);
        let view = cx.weak_entity();
        let open = move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| this.open_link(url, window, cx));
        };
        let answer = col()
            .mt_3()
            .pl_4()
            .border_l_2()
            .border_color(ink(color, 0.45))
            .child(div().pb_1().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(color)).child(m.model.clone()))
            .children(steps(&m.tools).map(|s| small().pb_1().line_clamp(2).text_ellipsis().child(s)))
            .when(!m.reply.is_empty(), |d| d.child(TextView::markdown(SharedString::from(format!("old-reply-{}", m.id)), shown(&m.reply)).selectable(true).on_link_click(open)))
            .children(ending(m).map(|e| small().pt_1().child(e)));
        let asked = div().max_w(px(580.)).min_w_0().px_4().py_2().rounded(px(10.)).bg(rgb(HOVER)).child(shown(&m.prompt));
        col().flex_none().child(row().justify_end().child(asked)).child(answer)
    }

    /// Over the message box of a chat that goes on with an old one.
    pub(super) fn goes_on(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat().filter(|c| !c.running() && c.follows(c.messages.len()).is_some())?;
        let leave = Button::new("old-off").ghost().xsmall().icon(IconName::Close).tooltip("Start without it").accessibility_label("Start without the old chat").on_click(cx.listener(|this, _, window, cx| {
            let id = this.current.clone();
            this.leave_old(|known| known.id == id, window, cx);
            cx.notify();
        }));
        let text = format!("Goes on with “{}”. The model gets the end of it with your next message.", chat.known.title);
        Some(row().w_full().min_h(px(28.)).gap_2().child(small().flex_1().min_w_0().child(text)).child(leave).into_any_element())
    }
}

/// How a message ended, if it did not end well.
pub(super) fn ending(m: &Turn) -> Option<&'static str> {
    match m.status.as_str() {
        "stopped" => Some("Stopped."),
        "failed" => Some("This message failed."),
        _ if m.reply.is_empty() => Some("No answer was saved."),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST, shown, steps};

    #[test]
    fn a_very_long_text_is_cut() {
        assert_eq!(shown(" short "), "short");
        let long = shown(&"ä".repeat(MOST + 5));
        assert!(long.contains("too long") && long.chars().filter(|c| *c == 'ä').count() == MOST);
    }

    #[test]
    fn steps_stand_in_one_line() {
        assert_eq!(steps(""), None);
        assert_eq!(steps("Read a.rs").as_deref(), Some("1 step: Read a.rs"));
        assert_eq!(steps("Read a.rs\nBash cargo test").as_deref(), Some("2 steps: Read a.rs, Bash cargo test"));
    }
}
